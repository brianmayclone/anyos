// SPDX-License-Identifier: MIT
// TrueType faces read from a client's font file stream. The data is untrusted:
// every access goes through sf_bytes, and missing data reads as zero.
typedef struct { unsigned at, size; } SfTable;
typedef struct {
    Object base;
    Object *file, *stream;
    void *context;
    const uint8_t *data;
    unsigned size, directory, index, simulations;
    SfTable head, hhea, hmtx, cmap, loca, glyf, os2, post, name, chars;
    unsigned em, count, advances, format, symbol, collection;
} DwSfnt;
typedef struct { float x, y; uint8_t on, last; } SfPoint;
typedef struct { SfPoint *at; unsigned count, room, parts; Hr error; } SfOutline;
static const void *const dw_face_methods[49];
static Object dw_face;
static DwSfnt *dw_sfnt(Object *o) {
    return o && o != &dw_face && o->methods == dw_face_methods ? (DwSfnt *)o : NULL;
}
static const uint8_t *sf_bytes(const DwSfnt *f, SfTable t, unsigned at, unsigned n) {
    return at <= t.size && n <= t.size - at ? f->data + t.at + at : NULL;
}
static unsigned sf_u16(const DwSfnt *f, SfTable t, unsigned at) {
    const uint8_t *p = sf_bytes(f, t, at, 2);
    return p ? p[0] << 8 | p[1] : 0;
}
static int sf_i16(const DwSfnt *f, SfTable t, unsigned at) { return (int16_t)sf_u16(f, t, at); }
static unsigned sf_u32(const DwSfnt *f, SfTable t, unsigned at) {
    return sf_u16(f, t, at) << 16 | sf_u16(f, t, at + 2);
}
static SfTable sf_whole(const DwSfnt *f) { return (SfTable){0, f->size}; }
// The tag has its bytes in memory order, as in TryGetFontTable.
static SfTable sf_table(const DwSfnt *f, uint32_t tag) {
    SfTable all = sf_whole(f);
    unsigned n = sf_u16(f, all, f->directory + 4);
    for (unsigned i = 0; i < n; ++i) {
        unsigned at = f->directory + 12 + i * 16;
        if (sf_u32(f, all, at) != __builtin_bswap32(tag)) continue;
        SfTable t = {sf_u32(f, all, at + 8), sf_u32(f, all, at + 12)};
        if (t.at <= f->size && t.size <= f->size - t.at) return t;
        break;
    }
    return (SfTable){0, 0};
}
#define SF_TAG(a, b, c, d) ((uint32_t)(a) | (b) << 8 | (c) << 16 | (uint32_t)(d) << 24)
// Prefer full Unicode over the basic plane, and that over symbol encoding.
static void sf_charmap(DwSfnt *f) {
    unsigned best = 0, n = sf_u16(f, f->cmap, 2);
    for (unsigned i = 0; i < n; ++i) {
        unsigned platform = sf_u16(f, f->cmap, 4 + i * 8), encoding = sf_u16(f, f->cmap, 6 + i * 8);
        unsigned at = sf_u32(f, f->cmap, 8 + i * 8), format = sf_u16(f, f->cmap, at), rank = 0;
        if (at >= f->cmap.size) continue;
        if (format == 12 && ((platform == 3 && encoding == 10) || !platform)) rank = 3;
        else if (format == 4 && ((platform == 3 && encoding == 1) || !platform)) rank = 2;
        else if (format == 4 && platform == 3 && !encoding) rank = 1;
        if (rank <= best) continue;
        best = rank;
        f->format = format;
        f->symbol = rank == 1;
        f->chars = (SfTable){f->cmap.at + at, f->cmap.size - at};
    }
}
static unsigned sf_lookup(const DwSfnt *f, uint32_t cp) {
    SfTable t = f->chars;
    unsigned id = 0, lo = 0;
    if (f->format == 12) {
        unsigned hi = sf_u32(f, t, 12);
        if (hi > t.size / 12) hi = t.size / 12;
        while (lo < hi) {
            unsigned mid = lo + (hi - lo) / 2, at = 16 + mid * 12;
            if (cp < sf_u32(f, t, at)) hi = mid;
            else if (cp > sf_u32(f, t, at + 4)) lo = mid + 1;
            else { id = sf_u32(f, t, at + 8) + cp - sf_u32(f, t, at); break; }
        }
    } else if (f->format == 4 && cp <= 0xffff) {
        unsigned n = sf_u16(f, t, 6) / 2, hi = n;
        while (lo < hi) {
            unsigned mid = lo + (hi - lo) / 2;
            if (cp > sf_u16(f, t, 14 + mid * 2)) lo = mid + 1;
            else hi = mid;
        }
        unsigned start = 16 + (n + lo) * 2, first = sf_u16(f, t, start);
        if (lo < n && cp >= first) {
            unsigned slot = start + n * 4, offset = sf_u16(f, t, slot);
            id = offset ? sf_u16(f, t, slot + offset + (cp - first) * 2) : cp;
            if (id || !offset) id = (id + sf_u16(f, t, start + n * 2)) & 0xffff;
        }
    }
    return id < f->count ? id : 0;
}
static unsigned sf_glyph_index(const DwSfnt *f, uint32_t cp) {
    unsigned id = sf_lookup(f, cp);
    // Symbol fonts place their 8-bit characters at U+F000.
    return !id && f->symbol && cp < 256 ? sf_lookup(f, 0xf000 + cp) : id;
}
static SfTable sf_glyph(const DwSfnt *f, unsigned id) {
    int wide = sf_u16(f, f->head, 50) != 0;
    unsigned at = wide ? sf_u32(f, f->loca, id * 4) : sf_u16(f, f->loca, id * 2) * 2;
    unsigned end = wide ? sf_u32(f, f->loca, id * 4 + 4) : sf_u16(f, f->loca, id * 2 + 2) * 2;
    if (id >= f->count || end <= at || end > f->glyf.size) return (SfTable){0, 0};
    return (SfTable){f->glyf.at + at, end - at};
}
static DwGlyph sf_metrics(const DwSfnt *f, unsigned id) {
    SfTable g = sf_glyph(f, id);
    unsigned last = f->advances ? f->advances - 1 : 0, row = id < last ? id : last;
    unsigned bearing = id <= last ? id * 4 + 2 : f->advances * 4 + (id - f->advances) * 2;
    return (DwGlyph){sf_u16(f, f->hmtx, row * 4), sf_i16(f, f->hmtx, bearing),
                     sf_i16(f, g, 2), sf_i16(f, g, 4), sf_i16(f, g, 6), sf_i16(f, g, 8)};
}
static void sf_font_metrics(const DwSfnt *f, int16_t *out) {
    int ascent = sf_i16(f, f->hhea, 4), descent = -sf_i16(f, f->hhea, 6), gap = sf_i16(f, f->hhea, 8);
    if (f->os2.size >= 78) {
        if (sf_u16(f, f->os2, 62) & 128) { // USE_TYPO_METRICS
            ascent = sf_i16(f, f->os2, 68);
            descent = -sf_i16(f, f->os2, 70);
            gap = sf_i16(f, f->os2, 72);
        } else {
            int line = ascent + descent + gap;
            ascent = sf_u16(f, f->os2, 74);
            descent = sf_u16(f, f->os2, 76);
            gap = line > ascent + descent ? line - ascent - descent : 0;
        }
    }
    int sizes = f->os2.size >= 90;
    int16_t m[] = {f->em, ascent, descent, gap,
        sizes ? sf_i16(f, f->os2, 88) : sf_metrics(f, sf_glyph_index(f, 'H')).ymax,
        sizes ? sf_i16(f, f->os2, 86) : sf_metrics(f, sf_glyph_index(f, 'x')).ymax,
        sf_i16(f, f->post, 8), sf_i16(f, f->post, 10), sf_i16(f, f->os2, 28), sf_i16(f, f->os2, 26)};
    for (unsigned i = 0; i < 10; ++i) out[i] = m[i];
}

static SfPoint *sf_reserve(SfOutline *o, unsigned n) {
    if (o->error) return NULL;
    if (n > 65536 - o->count) { o->error = 0x88985000; return NULL; }
    if (o->count + n > o->room) {
        unsigned room = 2 * (o->count + n);
        SfPoint *grown = HeapAlloc(GetProcessHeap(), 0, room * sizeof *grown);
        if (!grown) { o->error = NO_MEMORY; return NULL; }
        for (unsigned i = 0; i < o->count; ++i) grown[i] = o->at[i];
        if (o->at) HeapFree(GetProcessHeap(), 0, o->at);
        o->at = grown;
        o->room = room;
    }
    return o->at + o->count;
}
static void sf_simple(const DwSfnt *f, SfTable g, unsigned contours, SfOutline *out) {
    unsigned n = sf_u16(f, g, 8 + contours * 2) + 1;
    unsigned at = 12 + contours * 2 + sf_u16(f, g, 10 + contours * 2);
    // One flag byte can repeat, but every axis needs a flag of its own.
    SfPoint *p = sf_reserve(out, n);
    if (!p) return;
    for (unsigned i = 0; i < n;) {
        const uint8_t *flag = sf_bytes(f, g, at++, 1);
        unsigned again = 1;
        if (flag && *flag & 8) {
            const uint8_t *repeat = sf_bytes(f, g, at++, 1);
            if (repeat) again += *repeat;
        }
        if (!flag) { out->error = 0x88985000; return; }
        while (again-- && i < n) p[i++] = (SfPoint){.on = *flag};
    }
    for (unsigned axis = 0; axis < 2; ++axis) {
        int value = 0;
        unsigned brief = 2 << axis, same_bit = 16 << axis;
        for (unsigned i = 0; i < n; ++i) {
            if (p[i].on & brief) {
                const uint8_t *step = sf_bytes(f, g, at++, 1);
                if (step) value += p[i].on & same_bit ? *step : -*step;
            } else if (!(p[i].on & same_bit)) {
                value += sf_i16(f, g, at);
                at += 2;
            }
            if (axis) p[i].y = value;
            else p[i].x = value;
        }
    }
    for (unsigned i = 0; i < n; ++i) p[i].on &= 1;
    for (unsigned i = 0; i < contours; ++i) {
        unsigned end = sf_u16(f, g, 10 + i * 2);
        if (end < n) p[end].last = 1;
    }
    out->count += n;
}
static void sf_load(const DwSfnt *f, unsigned id, SfOutline *out, unsigned depth) {
    SfTable g = sf_glyph(f, id);
    if (!g.size || out->error) return;
    int contours = sf_i16(f, g, 0);
    if (contours > 0) sf_simple(f, g, contours, out);
    if (contours >= 0) return;
    if (depth == 8) { out->error = 0x88985000; return; }
    unsigned base = out->count, at = 10, flags;
    do {
        if (at + 4 > g.size || ++out->parts > 256) { out->error = 0x88985000; return; }
        flags = sf_u16(f, g, at);
        unsigned child = sf_u16(f, g, at + 2), first = out->count;
        int a, b;
        if (flags & 1) {
            a = sf_i16(f, g, at + 4);
            b = sf_i16(f, g, at + 6);
            at += 8;
        } else {
            unsigned both = sf_u16(f, g, at + 4);
            a = (int8_t)(both >> 8);
            b = (int8_t)both;
            if (!(flags & 2)) { a &= 255; b &= 255; }
            at += 6;
        }
        float xx = 1, xy = 0, yx = 0, yy = 1;
        if (flags & 0x8) {
            xx = yy = sf_i16(f, g, at) / 16384.f;
            at += 2;
        } else if (flags & 0x40) {
            xx = sf_i16(f, g, at) / 16384.f;
            yy = sf_i16(f, g, at + 2) / 16384.f;
            at += 4;
        } else if (flags & 0x80) {
            xx = sf_i16(f, g, at) / 16384.f;
            xy = sf_i16(f, g, at + 2) / 16384.f;
            yx = sf_i16(f, g, at + 4) / 16384.f;
            yy = sf_i16(f, g, at + 6) / 16384.f;
            at += 8;
        }
        sf_load(f, child, out, depth + 1);
        if (out->error) return;
        for (unsigned i = first; i < out->count; ++i) {
            SfPoint *p = out->at + i;
            float x = p->x, y = p->y;
            p->x = xx * x + yx * y;
            p->y = xy * x + yy * y;
        }
        float dx = a, dy = b;
        if (!(flags & 2)) { // match a point of the glyph so far with one of the component
            unsigned to = (uint16_t)a, from = (uint16_t)b;
            if (to >= first - base || from >= out->count - first) { out->error = 0x88985000; return; }
            dx = out->at[base + to].x - out->at[first + from].x;
            dy = out->at[base + to].y - out->at[first + from].y;
        } else if (flags & 0x800) { // SCALED_COMPONENT_OFFSET
            dx = a * __builtin_sqrtf(xx * xx + xy * xy);
            dy = b * __builtin_sqrtf(yx * yx + yy * yy);
        }
        for (unsigned i = first; i < out->count; ++i) {
            out->at[i].x += dx;
            out->at[i].y += dy;
        }
    } while (flags & 0x20);
}

// Localized strings with the English name of a font.
typedef struct { Object base; unsigned length; uint16_t text[]; } DwName;
static const void *const dw_name_methods[9];
static Hr sf_name(const DwSfnt *f, unsigned id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    unsigned n = sf_u16(f, f->name, 2), text = sf_u16(f, f->name, 4), found = 0, best = 0;
    for (unsigned i = 0; i < n; ++i) {
        unsigned at = 6 + i * 12, language = sf_u16(f, f->name, at + 4);
        if (sf_u16(f, f->name, at) != 3 || sf_u16(f, f->name, at + 6) != id) continue;
        unsigned rank = language == 0x409 ? 3 : (language & 0x3ff) == 9 ? 2 : 1;
        if (rank > best) { best = rank; found = at; }
    }
    if (!best) return 0;
    unsigned length = sf_u16(f, f->name, found + 8) / 2;
    DwName *s = create(NULL, dw_name_methods, sizeof *s + (length + 1) * 2);
    if (!s) return NO_MEMORY;
    s->length = length;
    for (unsigned i = 0; i < length; ++i)
        s->text[i] = sf_u16(f, f->name, text + sf_u16(f, f->name, found + 10) + i * 2);
    s->text[length] = 0;
    *out = s;
    return 0;
}
static Hr dw_name_text_size(DwName *s, unsigned i, unsigned *length) {
    if (i || !length) return BAD_ARG;
    *length = s->length;
    return 0;
}
static Hr dw_name_text(DwName *s, unsigned i, uint16_t *out, unsigned cap) {
    if (i || !out) return BAD_ARG;
    if (cap <= s->length) return 0x8007007a;
    for (unsigned j = 0; j <= s->length; ++j) out[j] = s->text[j];
    return 0;
}
static Hr dw_name_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    return same(iid, &unknown) || same(iid, &dw_strings_id) ? dw_return_object(o, out) : NO_INTERFACE;
}
static const void *const dw_name_methods[] = {
    dw_name_query, retain, release, dw_one, dw_find_name, dw_locale_size,
    dw_get_locale_name, dw_name_text_size, dw_name_text
};
