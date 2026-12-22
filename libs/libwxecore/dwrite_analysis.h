// SPDX-License-Identifier: MIT
// IDWriteTextAnalyzer and IDWriteTextAnalyzer1. Script numbers index
// unicode_scripts; the first four equal the Uniscribe engines. Fonts are used
// through their interface, one glyph per code point and no OpenType layout.
#include "unicode_text.h"
typedef struct { uint16_t script; unsigned shapes; } DwScript; // shapes: 1 = no visual
typedef struct { float advance, ascender; } DwGlyphOffset;
typedef struct { float least, most, squeeze; unsigned flags; } DwJustify;
enum { DW_JUSTIFY_MASK = 15, DW_CLUSTER = 0x10, DW_DIACRITIC = 0x20, DW_ZERO_WIDTH = 0x40, DW_BLANK = 2 };
enum { DW_BUFFER = 0x8007007a };
typedef struct {
    UnicodeChar *chars;
    uint16_t *text;
    uint8_t *breaks;
    unsigned count, units;
} DwText;
static unsigned dw_decode(const uint16_t *s, unsigned n, uint32_t *cp) {
    *cp = *s;
    if (n > 1 && *s >= 0xd800 && *s <= 0xdbff && s[1] >= 0xdc00 && s[1] <= 0xdfff) {
        *cp = 0x10000 + ((uint32_t)(*s - 0xd800) << 10) + s[1] - 0xdc00;
        return 2;
    }
    return 1;
}
// Copy the range out of the application's source; it may come in pieces.
static Hr dw_read(Object *source, unsigned pos, unsigned len, DwText *t) {
    typedef Hr (*Read)(Object *, unsigned, const uint16_t **, unsigned *);
    *t = (DwText){0};
    if (len > 0x4000000 || len > UINT32_MAX - pos) return BAD_ARG;
    uint8_t *block = HeapAlloc(GetProcessHeap(), 8, len * (sizeof(UnicodeChar) + 3) + 1);
    if (!block) return NO_MEMORY;
    t->chars = (UnicodeChar *)block;
    t->text = (uint16_t *)(t->chars + len);
    t->breaks = (uint8_t *)(t->text + len);
    t->units = len;
    Hr hr = 0;
    for (unsigned done = 0; done < len;) {
        const uint16_t *part = NULL;
        unsigned n = 0;
        hr = ((Read)source->methods[3])(source, pos + done, &part, &n);
        if ((int32_t)hr >= 0 && (!part || !n)) hr = BAD_ARG;
        if ((int32_t)hr < 0) break;
        for (hr = 0; n && done < len; n--) t->text[done++] = *part++;
    }
    for (unsigned i = 0; !hr && i < len;) {
        uint32_t cp;
        i += dw_decode(t->text + i, len - i, &cp);
        unicode_classify(t->chars + t->count++, cp);
    }
    if (hr) HeapFree(GetProcessHeap(), 0, block);
    return hr;
}
static void dw_free_text(DwText *t) { HeapFree(GetProcessHeap(), 0, t->chars); }
static unsigned dw_char_units(const UnicodeChar *c) { return 1 + (c->cp > 0xffff); }

static int dw_invisible(uint32_t c) {
    return c < 32 || (c >= 0x7f && c < 0xa0) || c == 0xad || (c >= 0x200b && c <= 0x200f) ||
           (c >= 0x2028 && c <= 0x202e) || (c >= 0x2060 && c <= 0x206f) || c == 0xfeff ||
           (c >= 0xfff9 && c <= 0xfffb) || (c >= 0xfe00 && c <= 0xfe0f);
}
static Hr dw_analyze_script(Object *o, Object *source, unsigned pos, unsigned len, Object *sink) {
    (void)o;
    if (!source || !sink) return BAD_ARG;
    if (!len) return 0;
    DwText t;
    Hr hr = dw_read(source, pos, len, &t);
    if (hr) return hr;
    // Common and inherited characters continue the script before them, at the
    // start they join the first script that follows.
    unsigned script = SCRIPT_COMMON;
    for (unsigned i = 0; i < t.count && script == SCRIPT_COMMON; i++)
        if (t.chars[i].script != SCRIPT_INHERITED) script = t.chars[i].script;
    DwScript run = {script, 0};
    unsigned start = 0, at = 0;
    typedef Hr (*Write)(Object *, unsigned, unsigned, const DwScript *);
    for (unsigned i = 0; !hr && i <= t.count; i++) {
        DwScript next = run;
        if (i < t.count) {
            unsigned s = t.chars[i].script;
            if (s != SCRIPT_COMMON && s != SCRIPT_INHERITED) next.script = s;
            next.shapes = dw_invisible(t.chars[i].cp);
        }
        if (at > start && (i == t.count || next.script != run.script || next.shapes != run.shapes)) {
            hr = ((Write)sink->methods[3])(sink, pos + start, at - start, &run);
            if ((int32_t)hr >= 0) hr = 0;
            start = at;
        }
        run = next;
        if (i < t.count) at += dw_char_units(t.chars + i);
    }
    dw_free_text(&t);
    return hr;
}
static Hr dw_analyze_bidi(Object *o, Object *source, unsigned pos, unsigned len, Object *sink) {
    (void)o;
    if (!source || !sink) return BAD_ARG;
    if (!len) return 0;
    DwText t;
    Hr hr = dw_read(source, pos, len, &t);
    if (hr) return hr;
    int base = ((unsigned (*)(Object *))source->methods[5])(source) & 1;
    for (unsigned i = 0; i < t.count;) { // one paragraph after the other
        unsigned end = i;
        while (end < t.count && t.chars[end++].original != BC_B) {}
        bidi_resolve(t.chars + i, end - i, base);
        i = end;
    }
    typedef Hr (*Write)(Object *, unsigned, unsigned, uint8_t, uint8_t);
    unsigned start = 0, at = 0;
    for (unsigned i = 0; !hr && i < t.count; i++) {
        at += dw_char_units(t.chars + i);
        const UnicodeChar *c = t.chars + i;
        if (i + 1 < t.count && c[1].level == c->level && c[1].embedding == c->embedding) continue;
        hr = ((Write)sink->methods[5])(sink, pos + start, at - start, c->embedding, c->level);
        if ((int32_t)hr >= 0) hr = 0;
        start = at;
    }
    dw_free_text(&t);
    return hr;
}
static Hr dw_analyze_breaks(Object *o, Object *source, unsigned pos, unsigned len, Object *sink) {
    (void)o;
    if (!source || !sink) return BAD_ARG;
    if (!len) return 0;
    DwText t;
    Hr hr = dw_read(source, pos, len, &t);
    if (hr) return hr;
    // Conditions: 1 can break, 2 may not break, 3 must break. The code point
    // breaks fit into the same bytes because a character has one unit or two.
    enum { CAN = 1, NOT = 2, MUST = 3 };
    line_breaks(t.chars, t.count, t.breaks);
    unsigned last = t.chars[t.count - 1].line;
    unsigned after = last == LB_BK || last == LB_CR || last == LB_LF || last == LB_NL ? MUST : CAN;
    for (unsigned i = t.count, at = len; i--;) {
        const UnicodeChar *c = t.chars + i;
        static const uint8_t condition[] = {NOT, CAN, MUST};
        unsigned before = condition[t.breaks[i]];
        unsigned flags = (c->line == LB_SP || (c->cp >= 9 && c->cp <= 13) || c->cp == 0x85 || c->cp == 0x1680 ||
                          (c->cp >= 0x2000 && c->cp <= 0x200a && c->cp != 0x2007) || c->cp == 0x2028 ||
                          c->cp == 0x2029 || c->cp == 0x205f || c->cp == 0x3000 ? 0x10 : 0) |
                         (c->cp == 0xad ? 0x20 : 0);
        if (dw_char_units(c) == 2) {
            t.breaks[--at] = NOT | after << 2 | flags;
            t.breaks[--at] = before | NOT << 2 | flags;
        } else t.breaks[--at] = before | after << 2 | flags;
        after = before;
    }
    hr = ((Hr (*)(Object *, unsigned, unsigned, const uint8_t *))sink->methods[4])(sink, pos, len, t.breaks);
    dw_free_text(&t);
    return (int32_t)hr < 0 ? hr : 0;
}

// IDWriteNumberSubstitution carries the zero of the digits to use.
typedef struct { Object base; uint32_t zero; } DwNumbers;
static const Guid dw_numbers_id = {0x14885cc9,0xbab0,0x4f90,{0xb6,0xed,0x5c,0x36,0x6a,0x2c,0xd0,0x3d}};
static Hr dw_numbers_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    return same(iid, &unknown) || same(iid, &dw_numbers_id) ? dw_return_object(o, out) : NO_INTERFACE;
}
static const void *const dw_numbers_methods[] = {dw_numbers_query, retain, release};
static Hr dw_create_numbers(Object *factory, unsigned method, const uint16_t *locale, int ignore, void **out) {
    (void)factory; (void)ignore;
    if (!out) return POINTER;
    *out = NULL;
    if (method > 4) return BAD_ARG;
    static const struct { uint16_t name[4]; uint32_t zero; } digits[] = {
        {L"ar",0x660}, {L"fa",0x6f0}, {L"ur",0x6f0}, {L"hi",0x966}, {L"mr",0x966}, {L"ne",0x966},
        {L"bn",0x9e6}, {L"as",0x9e6}, {L"pa",0xa66}, {L"gu",0xae6}, {L"or",0xb66}, {L"ta",0xbe6},
        {L"te",0xc66}, {L"kn",0xce6}, {L"ml",0xd66}, {L"th",0xe50}, {L"lo",0xed0}, {L"bo",0xf20},
        {L"my",0x1040}, {L"km",0x17e0}, {L"mn",0x1810}
    };
    DwNumbers *n = create(NULL, dw_numbers_methods, sizeof *n);
    if (!n) return NO_MEMORY;
    n->zero = '0';
    if (method >= 3)
        for (unsigned i = 0; i < sizeof digits / sizeof *digits; i++)
            if (dw_locale_covers(digits[i].name, locale)) n->zero = digits[i].zero;
    *out = n;
    return 0;
}

static int dw_marks(const UnicodeChar *c) { return c->original == BC_NSM || c->line == LB_ZWJ; }
static uint32_t dw_mirror(uint32_t cp) {
    if (cp == '<') return '>';
    if (cp == '>') return '<';
    if (cp == 0xab) return 0xbb;
    if (cp == 0xbb) return 0xab;
    for (unsigned i = 0; cp < 0x10000 && i < sizeof unicode_brackets / sizeof *unicode_brackets; i++)
        for (unsigned k = 0; k < 2; k++) if (unicode_brackets[i][k] == cp) return unicode_brackets[i][!k];
    return cp;
}
static Hr dw_lookup(Object *face, const uint32_t *cp, unsigned n, uint16_t *out) {
    return ((Hr (*)(Object *, const uint32_t *, unsigned, uint16_t *))face->methods[11])(face, cp, n, out);
}
// Glyphs stay in logical order for both directions, as DrawGlyphRun expects.
static Hr dw_get_glyphs(Object *o, const uint16_t *text, unsigned len, Object *face, int sideways, int rtl,
                        const DwScript *script, const uint16_t *locale, DwNumbers *numbers,
                        const void *features, const unsigned *lengths, unsigned ranges, unsigned room,
                        uint16_t *clusters, uint16_t *text_props, uint16_t *glyphs, uint16_t *props,
                        unsigned *actual) {
    (void)o; (void)sideways; (void)locale; (void)features; (void)lengths; (void)ranges;
    if (!text || !len || !face || !script || !clusters || !text_props || !glyphs || !props || !actual)
        return BAD_ARG;
    *actual = 0;
    if (len > 65535) return BAD_ARG;
    unsigned n = 0, cluster = 0;
    for (unsigned i = 0; i < len;) {
        UnicodeChar c;
        uint32_t cp;
        unsigned width = dw_decode(text + i, len - i, &cp);
        unicode_classify(&c, cp);
        if (n == room) return DW_BUFFER;
        int mark = i && dw_marks(&c), hidden = script->shapes & 1 || dw_invisible(cp);
        if (!mark) cluster = n;
        if (hidden) cp = ' ';
        else if (rtl) cp = dw_mirror(cp);
        else if (cp >= '0' && cp <= '9' && numbers && numbers->base.methods == dw_numbers_methods)
            cp += numbers->zero - '0';
        Hr hr = dw_lookup(face, &cp, 1, glyphs + n);
        if (hr) return hr;
        props[n] = (mark ? DW_DIACRITIC : DW_CLUSTER) | (hidden ? DW_ZERO_WIDTH : 0) |
                   (mark || hidden ? 0 : usp_space(cp) ? DW_BLANK : 1);
        for (unsigned k = 0; k < width; k++) {
            clusters[i + k] = cluster;
            text_props[i + k] = 0;
        }
        i += width;
        n++;
        // Shaping never reaches over a cluster boundary.
        if (i < len) {
            dw_decode(text + i, len - i, &cp);
            unicode_classify(&c, cp);
            if (!dw_marks(&c)) text_props[i - 1] |= 4;
        }
    }
    for (unsigned i = 0; i < len; i++) // a character that is alone in its cluster
        if ((!i || clusters[i - 1] != clusters[i]) && (i + 1 == len || clusters[i + 1] != clusters[i]))
            text_props[i] |= 1;
    *actual = n;
    return 0;
}
static Hr dw_advances(Object *face, const uint16_t *glyphs, const uint16_t *props, unsigned n, float em,
                      float dpi, const Matrix *m, int gdi, int natural, int sideways,
                      float *advances, DwGlyphOffset *offsets) {
    int16_t metrics[10];
    ((void (*)(Object *, int16_t *))face->methods[8])(face, metrics);
    float unit = em / (uint16_t)metrics[0];
    for (unsigned i = 0; i < n; i++) {
        DwGlyphMetrics g;
        Hr hr;
        if (sideways) { // no vertical metrics in the face: ascent plus descent
            g.advance = (uint16_t)metrics[1] + (uint16_t)metrics[2];
            hr = 0;
        } else if (gdi) hr = ((Hr (*)(Object *, float, float, const Matrix *, int, const uint16_t *, unsigned,
                               DwGlyphMetrics *, int))face->methods[17])(face, em, dpi, m, natural, glyphs + i, 1, &g, 0);
        else hr = ((Hr (*)(Object *, const uint16_t *, unsigned, DwGlyphMetrics *, int))face->methods[10])
                  (face, glyphs + i, 1, &g, 0);
        if (hr) return hr;
        advances[i] = props[i] & (DW_DIACRITIC | DW_ZERO_WIDTH) ? 0 : g.advance * unit;
        offsets[i] = (DwGlyphOffset){0, 0};
    }
    return 0;
}
static Hr dw_place(Object *o, const uint16_t *text, const uint16_t *clusters, uint16_t *text_props, unsigned len,
                   const uint16_t *glyphs, const uint16_t *props, unsigned n, Object *face, float em,
                   int sideways, int rtl, const DwScript *script, const uint16_t *locale, const void *features,
                   const unsigned *lengths, unsigned ranges, float *advances, DwGlyphOffset *offsets) {
    (void)o; (void)rtl; (void)locale; (void)features; (void)lengths; (void)ranges; (void)len;
    if (!text || !clusters || !text_props || !glyphs || !props || !face || !script || !advances || !offsets ||
        !(em >= 0) || !__builtin_isfinite(em)) return BAD_ARG;
    return dw_advances(face, glyphs, props, n, em, 1, NULL, 0, 0, sideways, advances, offsets);
}
static Hr dw_place_gdi(Object *o, const uint16_t *text, const uint16_t *clusters, uint16_t *text_props, unsigned len,
                       const uint16_t *glyphs, const uint16_t *props, unsigned n, Object *face, float em,
                       float dpi, const Matrix *m, int natural, int sideways, int rtl, const DwScript *script,
                       const uint16_t *locale, const void *features, const unsigned *lengths, unsigned ranges,
                       float *advances, DwGlyphOffset *offsets) {
    (void)o; (void)rtl; (void)locale; (void)features; (void)lengths; (void)ranges; (void)len;
    if (!text || !clusters || !text_props || !glyphs || !props || !face || !script || !advances || !offsets)
        return BAD_ARG;
    return dw_advances(face, glyphs, props, n, em, dpi, m, 1, natural, sideways, advances, offsets);
}

// The glyphs of a cluster end where the next cluster in the map begins.
static unsigned dw_cluster_end(const uint16_t *props, unsigned i, unsigned n) {
    for (i++; i < n && !(props[i] & DW_CLUSTER); i++) {}
    return i;
}
static Hr dw_spacing(Object *o, float leading, float trailing, float least, unsigned len, unsigned n,
                     const uint16_t *clusters, const float *advances, const DwGlyphOffset *offsets,
                     const uint16_t *props, float *new_advances, DwGlyphOffset *new_offsets) {
    (void)o; (void)len;
    if (!(least >= 0) || (n && (!clusters || !advances || !offsets || !props || !new_advances || !new_offsets)))
        return BAD_ARG;
    for (unsigned i = 0; i < n;) {
        unsigned end = dw_cluster_end(props, i, n);
        float before = leading, after = trailing, total = 0;
        for (unsigned k = i; k < end; k++) total += advances[k];
        if (props[i] & DW_ZERO_WIDTH) before = after = 0;
        else if (total + before + after < least) {
            float missing = (least - total - before - after) / 2;
            before += missing;
            after += missing;
        }
        for (unsigned k = i; k < end; k++) {
            new_advances[k] = advances[k];
            new_offsets[k] = offsets[k];
        }
        // Space before the cluster moves its first glyph; the marks follow
        // the pen, which the wider first advance already moves.
        new_offsets[i].advance += before;
        new_advances[i] += before;
        new_advances[end - 1] += after;
        i = end;
    }
    return 0;
}
static Hr dw_baseline(Object *o, Object *face, unsigned baseline, int vertical, int simulate,
                      const DwScript *script, const uint16_t *locale, int *coordinate, int *exists) {
    (void)o; (void)vertical; (void)script; (void)locale;
    if (!face || !coordinate || !exists || baseline > 8) return BAD_ARG;
    *coordinate = *exists = 0; // the installed face has no BASE table
    if (!simulate) return 0;
    int16_t metrics[10];
    ((void (*)(Object *, int16_t *))face->methods[8])(face, metrics);
    int ascent = (uint16_t)metrics[1], descent = (uint16_t)metrics[2], cap = (uint16_t)metrics[4];
    const int value[] = {0, 0, (ascent - descent) / 2, cap / 2, cap, -descent, ascent, -descent, ascent};
    *coordinate = value[baseline];
    return 0;
}
static Hr dw_script_properties(Object *o, DwScript script, unsigned *out) {
    (void)o;
    if (!out) return POINTER;
    if (script.script >= sizeof unicode_scripts / sizeof *unicode_scripts) return BAD_ARG;
    unsigned number = unicode_scripts[script.script].number;
    out[0] = unicode_scripts[script.script].code;
    out[1] = number;
    out[2] = 1;
    out[3] = number == 160 || number == 135 ? 0x640 : ' '; // kashida for Arabic and Syriac
    int block = number == 500 || number == 410 || number == 411 || number == 285 || number == 460;
    int joined = number == 160 || number == 135 || number == 145 || number == 165 || number == 140;
    int words = !block && number != 352 && number != 356 && number != 355 && number != 350;
    int clusters = number >= 310 && number <= 367 && number != 360;
    // caret to clusters, word dividers, discrete, block, distributed, connected, cursive
    out[4] = clusters | words << 1 | (!joined && !block) << 2 | block << 3 |
             (number == 352 || number == 356) << 4 | (number == 315 || number == 325 || number == 310) << 5 |
             joined << 6;
    return 0;
}
// Simple text needs neither shaping nor reordering: one glyph per character.
static int dw_simple(const UnicodeChar *c) {
    return c->cp < 0x10000 && !dw_marks(c) && c->bidi != BC_R && c->bidi != BC_AL && c->bidi != BC_AN &&
           (c->script <= 3 || c->script == SCRIPT_UNKNOWN || unicode_scripts[c->script].number >= 400 ||
            unicode_scripts[c->script].number == 286 || unicode_scripts[c->script].number == 230 ||
            unicode_scripts[c->script].number == 240) &&
           !(c->cp >= 0x200b && dw_invisible(c->cp));
}
static Hr dw_complexity(Object *o, const uint16_t *text, unsigned len, Object *face, int *simple,
                        unsigned *read, uint16_t *glyphs) {
    (void)o;
    if (!simple || !read || !face || (len && !text)) return BAD_ARG;
    *simple = 0;
    *read = 0;
    for (unsigned i = 0; i < len;) {
        UnicodeChar c;
        uint32_t cp;
        unsigned width = dw_decode(text + i, len - i, &cp);
        unicode_classify(&c, cp);
        c.bidi = c.original;
        int now = dw_simple(&c);
        if (!i) *simple = now;
        else if (now != *simple) break;
        if (now && glyphs) {
            Hr hr = dw_lookup(face, &cp, 1, glyphs + i);
            if (hr) return hr;
        }
        i += width;
        *read = i;
    }
    return 0;
}

// Flags: expansion and compression priority, then residual expansion and
// compression, then apply to the leading and trailing edge.
static Hr dw_opportunities(Object *o, Object *face, float em, DwScript script, unsigned len, unsigned n,
                           const uint16_t *text, const uint16_t *clusters, const uint16_t *props, DwJustify *out) {
    (void)o; (void)text; (void)clusters; (void)len;
    if (!face || !(em >= 0) || (n && (!props || !out)) ||
        script.script >= sizeof unicode_scripts / sizeof *unicode_scripts) return BAD_ARG;
    for (unsigned i = 0; i < n; i++) {
        int blank = (props[i] & DW_JUSTIFY_MASK) == DW_BLANK, last = i + 1 == n || (props[i + 1] & DW_CLUSTER);
        out[i] = (DwJustify){0};
        if (!last || props[i] & DW_ZERO_WIDTH) continue;
        if (blank) out[i] = (DwJustify){0, em / 2, em / 8, 2 | 2 << 8 | 1 << 16 | 1 << 17 | 1 << 19};
        else out[i] = (DwJustify){0, 0, 0, 1 | 1 << 16 | 1 << 19};
    }
    return 0;
}
static Hr dw_justify(Object *o, float width, unsigned n, const DwJustify *chance, const float *advances,
                     const DwGlyphOffset *offsets, float *new_advances, DwGlyphOffset *new_offsets) {
    (void)o;
    if (!(width >= 0) || !__builtin_isfinite(width) ||
        (n && (!chance || !advances || !offsets || !new_advances || !new_offsets))) return BAD_ARG;
    float missing = width;
    for (unsigned i = 0; i < n; i++) {
        missing -= advances[i];
        new_advances[i] = advances[i];
        new_offsets[i] = offsets[i];
    }
    int shrink = missing < 0;
    if (shrink) missing = -missing;
    // Level by level from the highest priority, first within the limits, then
    // unlimited where residual space is allowed. The last glyph ends the line.
    for (int pass = 0; pass < 2 && missing > 0; pass++) {
        for (int level = 255; level > 0 && missing > 0; level--) {
            float room = 0, sign = shrink ? -1.f : 1.f;
            for (unsigned i = 0; i + 1 < n; i++) {
                if ((int)(chance[i].flags >> (shrink ? 8 : 0) & 255) != level) continue;
                if (pass) room += chance[i].flags >> (shrink ? 17 : 16) & 1;
                else room += shrink ? chance[i].squeeze : chance[i].most;
            }
            if (!(room > 0)) continue;
            float share = pass || room > missing ? missing / room : 1;
            for (unsigned i = 0; i + 1 < n; i++) {
                if ((int)(chance[i].flags >> (shrink ? 8 : 0) & 255) != level) continue;
                float part = pass ? (float)(chance[i].flags >> (shrink ? 17 : 16) & 1)
                                  : shrink ? chance[i].squeeze : chance[i].most;
                new_advances[i] += sign * part * share;
            }
            missing = pass || room >= missing ? 0 : missing - room;
        }
    }
    return 0;
}
// No script of the installed face inserts justification glyphs.
static Hr dw_justified_glyphs(Object *o, Object *face, float em, DwScript script, unsigned len, unsigned n,
                              unsigned room, const uint16_t *clusters, const uint16_t *glyphs,
                              const float *advances, const float *justified, const DwGlyphOffset *offsets,
                              const uint16_t *props, unsigned *actual, uint16_t *new_clusters,
                              uint16_t *new_glyphs, float *new_advances, DwGlyphOffset *new_offsets) {
    (void)o; (void)em; (void)script; (void)advances; (void)props;
    if (!face || !actual || (n && (!glyphs || !justified || !offsets || !new_glyphs || !new_advances ||
        !new_offsets)) || (len && new_clusters && !clusters)) return BAD_ARG;
    *actual = n;
    if (room < n) return DW_BUFFER;
    for (unsigned i = 0; i < n; i++) {
        new_glyphs[i] = glyphs[i];
        new_advances[i] = justified[i];
        new_offsets[i] = offsets[i];
    }
    for (unsigned i = 0; new_clusters && i < len; i++) new_clusters[i] = clusters[i];
    return 0;
}
