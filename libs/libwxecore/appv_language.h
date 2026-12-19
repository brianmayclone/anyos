// SPDX-License-Identifier: MIT
// Read-only App-V hive traversal. Only walk allocated cells reachable
// from the hive root. Do not mount the hive or import arbitrary settings.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef void (*LanguageSink)(const uint16_t *subkey, const uint16_t *name, uint32_t data);
typedef struct LanguageHive {
    const uint8_t *base;
    uint32_t length, remaining;
    uint16_t path[384];
    LanguageSink emit;
    void (*visit)(struct LanguageHive *, const uint8_t *, void *);
    void *context;
} LanguageHive;

static uint16_t hive16(const uint8_t *p) {
    return p[0] | ((uint16_t)p[1] << 8);
}

static uint32_t hive32(const uint8_t *p) {
    return hive16(p) | ((uint32_t)hive16(p + 2) << 16);
}

static const uint8_t *hive_cell(LanguageHive *h, uint32_t off, uint32_t need) {
    if (!h->remaining || (off & 7) || off > h->length - 4)
        return NULL;
    --h->remaining;
    const uint8_t *p = h->base + off;
    uint32_t size = 0u - hive32(p);
    if ((size & 7) || size < 4 + need || size > h->length - off)
        return NULL;
    return p + 4;
}

static int hive_match(const uint16_t *s, const uint16_t *name) {
    while (*s && *name && (*s | 32) == (*name | 32)) {
        ++s;
        ++name;
    }
    return !*s && !*name;
}

static int hive_name(const uint8_t *p, unsigned bytes, int compact, uint16_t *out, unsigned capacity) {
    unsigned n = compact ? bytes : bytes / 2;
    if (!n || n >= capacity || (!compact && (bytes & 1)))
        return 0;
    for (unsigned i = 0; i < n; ++i) {
        uint16_t c = compact ? p[i] : hive16(p + 2 * i);
        if (!c || c == '/' || c == 92)
            return 0;
        out[i] = c;
    }
    out[n] = 0;
    return n;
}

static void hive_values(LanguageHive *h, const uint8_t *key, int cultures) {
    uint32_t count = hive32(key + 36);
    if (!count || count > 256)
        return;
    const uint8_t *values = hive_cell(h, hive32(key + 40), count * 4);
    if (!values)
        return;
    for (unsigned i = 0; i < count; ++i) {
        uint32_t off = hive32(values + 4 * i);
        const uint8_t *v = hive_cell(h, off, 20);
        if (!v || hive16(v) != 0x6b76 || hive32(v + 12) != 4)
            continue;
        unsigned bytes = hive16(v + 2);
        uint16_t name[64];
        if (!hive_cell(h, off, 20 + bytes) ||
            !hive_name(v + 20, bytes, hive16(v + 16) & 1, name, 64))
            continue;
        if (!cultures && !hive_match(name, (const uint16_t *)u"SKULanguage"))
            continue;
        uint32_t len = hive32(v + 4);
        const uint8_t *data = len == 0x80000004 ? v + 8 :
                              len == 4 ? hive_cell(h, hive32(v + 8), 4) : NULL;
        if (data)
            h->emit(h->path, name, hive32(data));
    }
}

static void hive_key(LanguageHive *, uint32_t, unsigned, unsigned, int);
static void hive_children(LanguageHive *h, uint32_t off, unsigned depth, unsigned pos,
                          int language, unsigned levels) {
    if (!levels)
        return;
    const uint8_t *p = hive_cell(h, off, 4);
    if (!p)
        return;
    uint16_t sig = hive16(p), count = hive16(p + 2);
    unsigned stride = sig == 0x686c || sig == 0x666c ? 8 : 4;
    if ((stride == 4 && sig != 0x696c && sig != 0x6972) ||
        !hive_cell(h, off, 4 + stride * count))
        return;
    for (unsigned i = 0; i < count && h->remaining; ++i) {
        uint32_t child = hive32(p + 4 + i * stride);
        if (sig == 0x6972)
            hive_children(h, child, depth, pos, language, levels - 1);
        else
            hive_key(h, child, depth, pos, language);
    }
}

static void hive_key(LanguageHive *h, uint32_t off, unsigned depth, unsigned pos, int language) {
    if (depth > 15 || pos >= 382)
        return;
    const uint8_t *key = hive_cell(h, off, 76);
    if (!key || hive16(key) != 0x6b6e)
        return;
    if (depth) {
        unsigned bytes = hive16(key + 72);
        if (!hive_cell(h, off, 76 + bytes))
            return;
        if (pos)
            h->path[pos++] = 92;
        uint16_t *part = h->path + pos;
        unsigned n = hive_name(key + 76, bytes, hive16(key + 2) & 32, part, 384 - pos);
        if (!n)
            return;
        if (depth < 3) {
            if (!hive_match(part, (const uint16_t *)(depth == 1 ? u"REGISTRY" : u"MACHINE")))
                return;
        } else {
            if (depth == 3 && !hive_match(part, (const uint16_t *)u"Software"))
                return;
            pos += n;
            if (h->visit) {
                h->visit(h, key, h->context);
            }
            if (h->emit && language) {
                if (hive_match(part, (const uint16_t *)u"InstalledUICultures"))
                    hive_values(h, key, 1);
                return;
            }
            language = hive_match(part, (const uint16_t *)u"LanguageResources");
            if (h->emit && language)
                hive_values(h, key, 0);
        }
    }
    if (hive32(key + 20))
        hive_children(h, hive32(key + 28), depth + 1, pos, language, 3);
}

static void scan_appv_hive(const uint8_t *bytes, uint32_t size, LanguageSink sink,
                           void (*visit)(LanguageHive *, const uint8_t *, void *), void *context) {
    if (size < 8192 || size > 4194304 || hive32(bytes) != 0x66676572 ||
        hive32(bytes + 4) != hive32(bytes + 8))
        return;
    uint32_t length = hive32(bytes + 40);
    if (length < 4096 || length > size - 4096)
        return;
    LanguageHive h;
    h.base = bytes + 4096;
    h.length = length;
    h.remaining = 65536;
    h.emit = sink;
    h.visit = visit;
    h.context = context;
    hive_key(&h, hive32(bytes + 36), 0, 0, 0);
}

static inline void scan_language_hive(const uint8_t *bytes, uint32_t size, LanguageSink sink) {
    scan_appv_hive(bytes, size, sink, NULL, NULL);
}
