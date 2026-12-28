// SPDX-License-Identifier: MIT
// Win64 Uniscribe for simple horizontal runs on the installed system font.
// The script numbers are local indices into ScriptGetProperties.
#define USP_EXPORT __declspec(dllexport) Hr
typedef struct { uint16_t flags, state; } UspAnalysis;
typedef struct { int offset; UspAnalysis analysis; } UspItem;
typedef struct { unsigned language, flags; } UspProperties;
typedef struct {
    int bytes;
    uint16_t blank, missing, invalid, kashida;
    int kashida_width;
} UspFont;
enum { USP_PENDING = 0x8000000a, USP_NO_FONT = 0x80040200 };
static const UspProperties usp_properties[] = {
    {0,0}, {9,0}, {8 | (161u << 20),0}, {25 | (204u << 20),0}
};
static const UspProperties *const usp_list[] = {
    usp_properties, usp_properties + 1, usp_properties + 2, usp_properties + 3
};
static const unsigned usp_tags[] = {0,0x6e74616c,0x6b657267,0x6c727963}; // latn, grek, cyrl
USP_EXPORT ScriptGetProperties(const UspProperties *const **out, int *count) {
    if (!out && !count) return BAD_ARG;
    if (out) *out = usp_list;
    if (count) *count = sizeof usp_list / sizeof *usp_list;
    return 0;
}

// Keep face and pixel size in the opaque cache identity so placement can
// proceed without the original HDC. Never dereference a caller's token.
enum { USP_SIZES = 65536 };
static uint8_t usp_sizes[2 * USP_SIZES];
static int usp_em(Object *token) {
    uintptr_t offset = (uintptr_t)token - (uintptr_t)usp_sizes;
    return offset < sizeof usp_sizes ? (int)(offset % USP_SIZES) : 0;
}
static Object *usp_face(Object *token) {
    return (uintptr_t)token - (uintptr_t)usp_sizes >= USP_SIZES ? dw_fixed_face() : NULL;
}
static Hr usp_cache(Handle dc, Object **cache) {
    if (!cache) return BAD_ARG;
    if (*cache) return usp_em(*cache) ? 0 : BAD_ARG;
    if (!dc) return USP_PENDING;
    Handle font = GetCurrentObject(dc, 6);
    Object *face = gdi_file_face(dc);
    int em = face ? wxe_fixed_size(dc) : font ? wxe_font_height(font) : 0;
    if (em < 1 || em >= USP_SIZES) return BAD_ARG;
    *cache = (Object *)(usp_sizes + (face ? USP_SIZES : 0) + em);
    return 0;
}
USP_EXPORT ScriptFreeCache(Object **cache) {
    if (!cache || (*cache && !usp_em(*cache))) return BAD_ARG;
    *cache = NULL;
    return 0;
}
USP_EXPORT ScriptGetFontProperties(Handle dc, Object **cache, UspFont *out) {
    if (!out || out->bytes != sizeof *out) return BAD_ARG;
    Hr status = usp_cache(dc, cache);
    if (status) return status;
    Object *face = usp_face(*cache);
    *out = (UspFont){sizeof *out, dw_index(face, ' '), 0, dw_index(face, 0xfffd), 0xffff, 0};
    return 0;
}
USP_EXPORT ScriptGetCMap(Handle dc, Object **cache, const uint16_t *text, int n,
                         unsigned flags, uint16_t *out) {
    if (!text || !out || n < 0 || flags & ~1u) return BAD_ARG;
    Hr status = usp_cache(dc, cache);
    if (status) return status;
    Object *face = usp_face(*cache);
    for (int i = 0; i < n; ++i) {
        uint16_t c = text[i];
        if (flags & 1) {
            switch (c) {
            case '(': c = ')'; break; case ')': c = '('; break;
            case '<': c = '>'; break; case '>': c = '<'; break;
            case '[': c = ']'; break; case ']': c = '['; break;
            case '{': c = '}'; break; case '}': c = '{'; break;
            }
        }
        out[i] = dw_index(face, c);
        if (!out[i]) status = 1; // S_FALSE, unsupported character
    }
    return status;
}

// UAX #9 rule L2. Reverse contiguous ranges, highest level first.
USP_EXPORT ScriptLayout(int n, const uint8_t *levels, int *visual, int *logical) {
    if (!levels || n <= 0 || n > 0x1000000 || (!visual && !logical) || visual == logical)
        return BAD_ARG;
    int high = 0, low = 127;
    for (int i = 0; i < n; ++i) {
        if (levels[i] > 126) return BAD_ARG;
        if (levels[i] > high) high = levels[i];
        if ((levels[i] & 1) && levels[i] < low) low = levels[i];
    }
    int *order = visual ? visual : HeapAlloc(GetProcessHeap(), 0, n * sizeof(int));
    if (!order) return NO_MEMORY;
    for (int i = 0; i < n; ++i) order[i] = i;
    for (int level = high; level >= low; --level) {
        for (int i = 0; i < n;) {
            if (levels[i] < level) { ++i; continue; }
            int a = i;
            while (i < n && levels[i] >= level) ++i;
            for (int b = i - 1; a < b; ++a, --b) {
                int v = order[a];
                order[a] = order[b];
                order[b] = v;
            }
        }
    }
    if (logical)
        for (int i = 0; i < n; ++i) logical[order[i]] = i;
    if (!visual) HeapFree(GetProcessHeap(), 0, order);
    return 0;
}

static int usp_mark(uint16_t c) {
    return (c >= 0x300 && c <= 0x36f) || (c >= 0xdc00 && c <= 0xdfff) ||
           (c >= 0xfe00 && c <= 0xfe0f);
}
USP_EXPORT ScriptBreak(const uint16_t *text, int n, const UspAnalysis *analysis, uint8_t *out) {
    if (!text || !out || !analysis || n < 0) return BAD_ARG;
    for (int i = 0; i < n; ++i) {
        int space = usp_space(text[i]);
        int after = i && (usp_space(text[i - 1]) || text[i - 1] == '-');
        int stop = !usp_mark(text[i]) && !(i && text[i - 1] == 13 && text[i] == 10);
        out[i] = (space ? 2 : 0) | (stop ? 4 : 0) | (stop && after && !space ? 9 : 0);
    }
    return 0;
}
static unsigned usp_script(uint16_t c) {
    if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
        (c >= 0xc0 && c <= 0x24f) || (c >= 0x1e00 && c <= 0x1eff)) return 1;
    if (c >= 0x370 && c <= 0x3ff) return 2;
    if (c >= 0x400 && c <= 0x52f) return 3;
    return 0;
}
USP_EXPORT ScriptItemizeOpenType(const uint16_t *text, int n, int capacity,
                                 const unsigned *control, const uint16_t *state,
                                 UspItem *items, unsigned *tags, int *count) {
    if (!text || !items || n < 1 || capacity < 2) return BAD_ARG;
    // The controls choose digits, links, bidi rules and merged neutrals. None
    // of them changes left-to-right runs of these scripts.
    if ((state && (*state & 1)) || (control && (*control & 0xfc000000))) return dw_unsupported();
    int used = 0;
    unsigned current = 0;
    for (int i = 0; i < n; ++i) {
        unsigned script = usp_script(text[i]);
        if (used && (!script || script == current || !current)) {
            if (current || !script) continue;
            --used;
        } else {
            if (used + 1 >= capacity) return NO_MEMORY;
            items[used].offset = i;
        }
        current = script;
        items[used].analysis = (UspAnalysis){script, state ? *state : 0};
        if (tags) tags[used] = usp_tags[script];
        ++used;
    }
    items[used] = (UspItem){n,{0,0}};
    if (count) *count = used;
    return 0;
}
USP_EXPORT ScriptItemize(const uint16_t *text, int n, int capacity, const unsigned *control,
                         const uint16_t *state, UspItem *items, int *count) {
    return ScriptItemizeOpenType(text, n, capacity, control, state, items, NULL, count);
}

// The build-time TrueType index is sorted by script, language, feature.
static Hr usp_get_tags(Handle dc, Object **cache, const UspAnalysis *a,
                       unsigned script, unsigned lang, unsigned field,
                       int capacity, uint32_t *tags, int *count) {
    if (!count || capacity < 0 || (capacity && !tags)) return BAD_ARG;
    *count = 0;
    Hr hr = usp_cache(dc, cache);
    if (hr) return hr;
    unsigned engine = a ? a->flags & 1023 : 0;
    if (engine >= sizeof usp_tags / sizeof *usp_tags) return BAD_ARG;
    if (lang == 0x746c6664) lang = 0; // dflt
    unsigned previous = 0;
    for (unsigned i = 0; i < sizeof dw_layout_tags / sizeof *dw_layout_tags; ++i) {
        const uint32_t *row = dw_layout_tags[i];
        if ((engine && row[0] != usp_tags[engine]) || (field && row[0] != script) ||
            (field == 2 && row[1] != lang) || !row[field] || row[field] == previous) continue;
        previous = row[field];
        if (*count < capacity) tags[*count] = previous;
        ++*count;
    }
    return *count > capacity ? NO_MEMORY : 0;
}
USP_EXPORT ScriptGetFontScriptTags(Handle dc, Object **cache, const UspAnalysis *a,
                                   int capacity, uint32_t *tags, int *count) {
    return usp_get_tags(dc, cache, a, 0, 0, 0, capacity, tags, count);
}
USP_EXPORT ScriptGetFontLanguageTags(Handle dc, Object **cache, const UspAnalysis *a,
                                     unsigned script, int capacity, uint32_t *tags, int *count) {
    return usp_get_tags(dc, cache, a, script, 0, 1, capacity, tags, count);
}
USP_EXPORT ScriptGetFontFeatureTags(Handle dc, Object **cache, const UspAnalysis *a,
                                    unsigned script, unsigned lang, int capacity,
                                    uint32_t *tags, int *count) {
    return usp_get_tags(dc, cache, a, script, lang, 2, capacity, tags, count);
}

// Simple horizontal scripts using the same installed face and advances as
// GetGlyphIndicesW and GetCharABCWidthsI. Each cluster starts at a UTF-16
// code point and shares its index with following combining marks.
typedef struct { uint16_t visual, reserved; } UspGlyph;
typedef struct { int x,y; } UspOffset;
static Hr usp_run(Handle dc, Object **cache, const UspAnalysis *a,
                  const int *lengths, int ranges, int chars) {
    if (!a || ranges < 0 || chars < 1 || chars > 65535 ||
        (ranges && !lengths) || ranges > chars) return BAD_ARG;
    int left = chars;
    for (int i = 0; i < ranges; ++i) {
        if (lengths[i] < 0 || lengths[i] > left) return BAD_ARG;
        left -= lengths[i];
    }
    if (ranges && left) return BAD_ARG;
    if ((a->flags & 0x400) || (a->flags & 1023) >= sizeof usp_tags / sizeof *usp_tags)
        return USP_NO_FONT;
    return usp_cache(dc, cache);
}
// SCRIPT_VISATTR is two bytes. OpenType embeds it in a four-byte
// SCRIPT_GLYPHPROP. Preserve each caller's array stride.
static Hr usp_shape(Object *face, const uint16_t *text, int chars, int capacity, uint16_t *clusters,
        uint16_t *props, uint16_t *glyphs, UspGlyph *attrs, uint16_t *legacy, int *count) {
    int n = 0;
    for (int i = 0; i < chars;) {
        if (n == capacity) return NO_MEMORY;
        uint16_t c = text[i];
        unsigned cp = c;
        int pair = c >= 0xd800 && c <= 0xdbff && i + 1 < chars &&
                   text[i+1] >= 0xdc00 && text[i+1] <= 0xdfff;
        if (pair) cp = 0x10000 + (c - 0xd800) * 1024 + text[i+1] - 0xdc00;
        int mark = i && usp_mark(c);
        clusters[i] = mark ? clusters[i-1] : n;
        if (props) props[i] = !pair && !mark;
        if (pair) { clusters[i+1] = n; if (props) props[i+1] = 0; }
        glyphs[n] = dw_index(face, cp);
        uint16_t visual = (mark ? 0x60 : 0x10) | (usp_space(c) ? 4 : 2);
        if (attrs) attrs[n] = (UspGlyph){visual, 0};
        else legacy[n] = visual;
        ++n;
        i += 1 + pair;
    }
    *count = n;
    return 0;
}
USP_EXPORT ScriptShapeOpenType(Handle dc, Object **cache, UspAnalysis *a, unsigned script,
        unsigned lang, const int *lengths, const void *properties, int ranges,
        const uint16_t *text, int chars, int capacity, uint16_t *clusters, uint16_t *props,
        uint16_t *glyphs, UspGlyph *attrs, int *count) {
    (void)script; (void)lang; (void)properties;
    if (!text || !count || capacity < 0 || !clusters || !props || !glyphs || !attrs) return BAD_ARG;
    *count = 0;
    Hr hr = usp_run(dc, cache, a, lengths, ranges, chars);
    if (hr) return hr;
    return usp_shape(usp_face(*cache), text, chars, capacity, clusters, props, glyphs, attrs, NULL, count);
}
USP_EXPORT ScriptShape(Handle dc, Object **cache, const uint16_t *text, int chars,
        int capacity, UspAnalysis *a, uint16_t *glyphs, uint16_t *clusters,
        uint16_t *attrs, int *count) {
    if (!text || !count || capacity < 0 || !clusters || !glyphs || !attrs) return BAD_ARG;
    *count = 0;
    Hr hr = usp_run(dc, cache, a, NULL, 0, chars);
    if (hr) return hr;
    return usp_shape(usp_face(*cache), text, chars, capacity, clusters, NULL, glyphs, NULL, attrs, count);
}
static Hr usp_place(Object *token, const uint16_t *glyphs, const UspGlyph *attrs,
        const uint16_t *legacy, int n, int *advance, UspOffset *offset, GdiABC *abc) {

    Object *face = usp_face(token);
    DwSfnt *file = dw_sfnt(face);
    int design = file ? file->em : 2048, em = usp_em(token);
    int64_t total = 0;
    int first = 0, last = 0;
    for (int i = 0; i < n; ++i) {
        if (glyphs[i] >= dw_glyph_count(face)) return BAD_ARG;
        DwGlyph g = dw_glyph(face, glyphs[i]);
        uint16_t visual = attrs ? attrs[i].visual : legacy[i];
        advance[i] = visual & 0x40 ? 0 : glyph_scaled(g.width, em, design);
        offset[i] = (UspOffset){0,0};
        if (!i) first = glyph_scaled(g.left, em, design);
        last = advance[i] - glyph_scaled(g.left, em, design) - glyph_scaled(g.xmax - g.xmin, em, design);
        total += advance[i];
    }
    if (abc) *abc = (GdiABC){first, total > first + last ? total - first - last : 0, last};
    return 0;
}
USP_EXPORT ScriptPlaceOpenType(Handle dc, Object **cache, UspAnalysis *a, unsigned script,
        unsigned lang, const int *lengths, const void *properties, int ranges,
        const uint16_t *text, const uint16_t *clusters, const uint16_t *props, int chars,
        const uint16_t *glyphs, const UspGlyph *attrs, int n, int *advance,
        UspOffset *offset, GdiABC *abc) {
    (void)script; (void)lang; (void)properties;
    if (!text || !clusters || !props || !glyphs || !attrs || !advance || !offset ||
        n <= 0 || n > 65535) return BAD_ARG;
    Hr hr = usp_run(dc, cache, a, lengths, ranges, chars);
    if (hr) return hr;
    return usp_place(*cache, glyphs, attrs, NULL, n, advance, offset, abc);
}
USP_EXPORT ScriptPlace(Handle dc, Object **cache, const uint16_t *glyphs, int n,
        const uint16_t *attrs, UspAnalysis *a, int *advance, UspOffset *offset, GdiABC *abc) {
    if (!glyphs || !attrs || !advance || !offset) return BAD_ARG;
    Hr hr = usp_run(dc, cache, a, NULL, 0, n);
    if (hr) return hr;
    return usp_place(*cache, glyphs, NULL, attrs, n, advance, offset, abc);
}
USP_EXPORT ScriptGetLogicalWidths(const UspAnalysis *a, int chars, int n, const int *widths,
        const uint16_t *clusters, const uint16_t *attrs, int *out) {
    if (!a || chars < 1 || chars > 65535 || n < 1 || n > 65535 ||
        !widths || !clusters || !attrs || !out) return BAD_ARG;
    if (a->flags & 0x400) return USP_NO_FONT;
    if (clusters[0] != 0) return BAD_ARG;
    for (int i = 0; i < chars;) {
        int j = i + 1, start = clusters[i];
        while (j < chars && clusters[j] == start) ++j;
        int end = j < chars ? clusters[j] : n;
        if (start >= end || end > n) return BAD_ARG;
        int64_t total = 0;
        for (int k = start; k < end; ++k) total += widths[k];
        if (total < INT32_MIN || total > INT32_MAX) return BAD_ARG;
        int advance = (int)total / (j - i);
        out[i] = advance + (int)total % (j - i);
        for (++i; i < j; ++i) out[i] = advance;
    }
    return 0;
}
#undef USP_EXPORT
