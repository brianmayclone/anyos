// SPDX-License-Identifier: MIT
// PE32+: may a font be embedded (T2EMBED.DLL), and a font reduced to the
// glyphs of a document (FONTSUB.DLL). Glyph numbers do not change.
#include "calls64.h"
#include "font_embedding.h"
void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);
typedef uint64_t u64;

u32 GetFontData(Handle, u32, u32, void *, u32);

static u32 be16(const u8 *p) { return (u32)p[0] << 8 | p[1]; }
static u32 be32(const u8 *p) { return be16(p) << 16 | be16(p + 2); }
static void put16(u8 *p, u32 v) { p[0] = (u8)(v >> 8); p[1] = (u8)v; }
static void put32(u8 *p, u32 v) { put16(p, v >> 16); put16(p + 2, v); }

EXPORT int TTGetEmbeddingType(Handle dc, u32 *type) {
    u8 rights[2];
    if (!type) return E_PERMISSIONSINVALID;
    if (!dc) return E_HDCINVALID;
    if (GetFontData(dc, 0x322f534f, 8, rights, 2) != 2) return E_NOTATRUETYPEFONT; // OS/2, fsType
    u32 bits = be16(rights) & 14; // The least restrictive of several bits counts.
    *type = !bits ? EMBED_INSTALLABLE : bits & 8 ? EMBED_EDITABLE : bits & 4 ? EMBED_PREVIEWPRINT : EMBED_NOEMBEDDING;
    return E_NONE;
}
// Windows can exclude single fonts by a registry list, there is none here.
EXPORT int TTIsEmbeddingEnabled(Handle dc, int *enabled) {
    if (!enabled) return E_PBENABLEDINVALID;
    if (!dc) return E_HDCINVALID;
    *enabled = 1;
    return E_NONE;
}
EXPORT int TTIsEmbeddingEnabledForFacename(const char *name, int *enabled) {
    if (!enabled) return E_PBENABLEDINVALID;
    if (!name || !*name) return E_FACENAMEINVALID;
    *enabled = 1;
    return E_NONE;
}

typedef struct { const u8 *data; u32 size, tables, count; } Font;

static const u8 *table(const Font *f, u32 tag, u32 *size) {
    for (u32 i = 0; i < f->count; ++i) {
        const u8 *entry = f->data + f->tables + 16 * i;
        if (be32(entry) != tag) continue;
        u32 at = be32(entry + 8);
        *size = be32(entry + 12);
        return at <= f->size && *size <= f->size - at ? f->data + at : 0;
    }
    return 0;
}
// A character in a segment map (format 4)
static u32 glyph_of(const u8 *map, u32 size, u32 c) {
    if (size < 16) return 0;
    u32 twice = be16(map + 6);
    if (16 + 4 * twice > size) return 0;
    for (u32 i = 0; i < twice; i += 2) {
        if (c > be16(map + 14 + i)) continue;
        u32 first = be16(map + 16 + twice + i), delta = be16(map + 16 + 2 * twice + i), at = 16 + 3 * twice + i;
        if (c < first) return 0;
        u32 range = be16(map + at);
        if (!range) return (c + delta) & 0xffff;
        at += range + 2 * (c - first);
        if (at + 2 > size) return 0;
        u32 glyph = be16(map + at);
        return glyph ? (glyph + delta) & 0xffff : 0;
    }
    return 0;
}
static const u8 *character_map(const Font *f, u32 platform, u32 encoding, u32 *left) {
    u32 size;
    const u8 *cmap = table(f, 0x636d6170, &size);
    if (!cmap || size < 4) return 0;
    for (u32 i = 0, n = be16(cmap + 2); i < n && 12 + 8 * i <= size; ++i) {
        const u8 *entry = cmap + 4 + 8 * i;
        u32 at = be32(entry + 4);
        if (be16(entry) != platform || (encoding != 0xffff && be16(entry + 2) != encoding) || at > size || size - at < 16) continue;
        if (be16(cmap + at) != 4) continue;
        *left = size - at;
        return cmap + at;
    }
    return 0;
}

typedef struct { const u8 *glyf, *loca; u32 glyf_size, count; int wide; } Outlines;

static u32 offset_of(const Outlines *o, u32 glyph) {
    return o->wide ? be32(o->loca + 4 * glyph) : 2 * be16(o->loca + 2 * glyph);
}
static const u8 *outline(const Outlines *o, u32 glyph, u32 *size) {
    u32 at = offset_of(o, glyph), end = offset_of(o, glyph + 1);
    *size = at < end && end <= o->glyf_size ? end - at : 0;
    return o->glyf + at;
}
static u32 padded(const Outlines *o, u32 size) { return o->wide ? (size + 3) & ~3u : (size + 1) & ~1u; }
// Keep the parts of composed glyphs. Returns whether a new one came along.
static int keep_parts(const Outlines *o, u8 *keep, u32 glyph) {
    u32 size, at = 10, flags = 0x20;
    int more = 0;
    const u8 *p = outline(o, glyph, &size);
    if (size < 10 || !(p[0] & 0x80)) return 0;
    while (flags & 0x20 && at + 4 <= size) {
        flags = be16(p + at);
        u32 part = be16(p + at + 2);
        if (part < o->count && !keep[part]) keep[part] = 1, more = 1;
        at += 4 + (flags & 1 ? 4 : 2) + (flags & 8 ? 2 : flags & 0x40 ? 4 : flags & 0x80 ? 8 : 0);
    }
    return more;
}
static u32 checksum(const u8 *p, u32 size) {
    u32 sum = 0;
    for (u32 i = 0; i < size; i += 4) sum += be32(p + i); // The output is padded with zeros.
    return sum;
}

static u32 reduce(const Font *f, const Outlines *o, const u8 *keep, u8 *out) {
    u32 count = 0, power = 1, shift = 0, head = 0;
    for (u32 i = 0; i < f->count; ++i) count += be32(f->data + f->tables + 16 * i) != 0x44534947; // DSIG
    while (2 * power <= count) power *= 2, ++shift;
    memcpy(out, f->data + f->tables - 12, 4);
    put16(out + 4, count);
    put16(out + 6, 16 * power);
    put16(out + 8, shift);
    put16(out + 10, 16 * (count - power));
    u32 at = 12 + 16 * count, slot = 12;
    for (u32 i = 0; i < f->count; ++i) {
        u32 tag = be32(f->data + f->tables + 16 * i), size, start = at;
        const u8 *from = table(f, tag, &size);
        if (tag == 0x44534947) continue; // A signature holds for the whole font only.
        if (!from) return 0;
        if (tag == 0x676c7966) { // glyf
            for (u32 g = 0; g < o->count; ++g) {
                u32 n;
                const u8 *p = outline(o, g, &n);
                if (keep[g]) memcpy(out + at, p, n), at += padded(o, n);
            }
            size = at - start;
            at = (at + 3) & ~3u;
        } else if (tag == 0x6c6f6361) { // loca
            u32 where = 0;
            for (u32 g = 0; g <= o->count; ++g) {
                u32 n = 0;
                if (o->wide) put32(out + at + 4 * g, where);
                else put16(out + at + 2 * g, where / 2);
                if (g < o->count && keep[g]) outline(o, g, &n);
                where += padded(o, n);
            }
            size = (o->count + 1) * (o->wide ? 4 : 2);
            at += (size + 3) & ~3u;
        } else {
            memcpy(out + at, from, size);
            if (tag == 0x68656164 && size >= 12) put32(out + at + 8, 0), head = at; // head
            at += (size + 3) & ~3u;
        }
        put32(out + slot, tag);
        put32(out + slot + 4, checksum(out + start, size));
        put32(out + slot + 8, start);
        put32(out + slot + 12, size);
        slot += 16;
    }
    if (head) put32(out + head + 8, 0xb1b0afbau - checksum(out, at));
    return at;
}

EXPORT u32 CreateFontPackage(const u8 *source, u32 bytes, u8 **out, u32 *room, u32 *written, u16 flags, u16 face, u16 format,
                             u16 language, u16 platform, u16 encoding, const u16 *list, u16 listed, PackageAlloc allocate,
                             PackageRealloc reallocate, PackageFree release, void *reserved) {
    (void)language, (void)reallocate, (void)reserved;
    if (!source || !out || !room || !written || !allocate || !release || (listed && !list) || format || bytes < 12)
        return ERR_GENERIC; // Only complete subsets, no later additions to them
    u32 start = 0, size, maximum, loca_size, map_size = 0, more = 1;
    if (be32(source) == 0x74746366) { // ttcf
        if (!(flags & TTFCFP_FLAGS_TTC) || bytes < 16 || face >= be32(source + 8) || 16 + 4 * (u32)face > bytes) return ERR_GENERIC;
        start = be32(source + 12 + 4 * face);
        if (start > bytes - 12) return ERR_GENERIC;
    }
    Font f = {source, bytes, start + 12, be16(source + start + 4)};
    if (!f.count || 16 * f.count > bytes - f.tables) return ERR_GENERIC;
    const u8 *head = table(&f, 0x68656164, &size), *maxp = table(&f, 0x6d617870, &maximum);
    if (!head || size < 54 || !maxp || maximum < 6) return ERR_GENERIC;
    Outlines o = {.wide = be16(head + 50) != 0, .count = be16(maxp + 4)};
    o.glyf = table(&f, 0x676c7966, &o.glyf_size);
    o.loca = table(&f, 0x6c6f6361, &loca_size);
    if (!o.glyf || !o.loca || !o.count || (o.count + 1) * (o.wide ? 4 : 2) > loca_size) return ERR_GENERIC; // also CFF outlines
    const u8 *map = flags & TTFCFP_FLAGS_GLYPHLIST ? 0 : character_map(&f, platform, encoding, &map_size);
    if (!(flags & TTFCFP_FLAGS_GLYPHLIST) && !map) return ERR_GENERIC;

    u8 *keep = allocate(o.count);
    if (!keep) return ERR_MEM;
    memset(keep, 0, o.count);
    keep[0] = 1; // the sign for missing characters
    for (u32 i = 0; i < listed; ++i) {
        u32 glyph = map ? glyph_of(map, map_size, list[i]) : list[i];
        if (glyph < o.count) keep[glyph] = 1;
    }
    while (more) {
        more = 0;
        for (u32 g = 0; g < o.count; ++g) if (keep[g] && keep_parts(&o, keep, g)) more = 1;
    }
    u64 total = 12 + 20 * (u64)f.count; // directory and padding
    for (u32 i = 0; i < f.count; ++i) {
        u32 tag = be32(source + f.tables + 16 * i);
        if (tag == 0x676c7966) for (u32 g = 0; g < o.count; ++g) { if (keep[g]) outline(&o, g, &size), total += padded(&o, size); }
        else if (table(&f, tag, &size)) total += size;
    }
    u8 *result = total <= 0x7fffffff ? allocate((size_t)total) : 0;
    u32 used = 0;
    if (result) {
        memset(result, 0, (size_t)total);
        used = reduce(&f, &o, keep, result);
    }
    release(keep);
    if (!result) return ERR_MEM;
    if (!used) return release(result), ERR_GENERIC;
    *out = result;
    *room = (u32)total;
    *written = used;
    return 0;
}
