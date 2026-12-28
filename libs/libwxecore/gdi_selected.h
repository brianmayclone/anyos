// SPDX-License-Identifier: MIT
// Win64 GDI uses the same two installed faces as DirectWrite. The regular
// face has compiled tables, while the fixed face owns a mapped SFNT stream.
// Only the permanently retained installed face can back the reverse map.
int wxe_fixed_size(Handle dc);
static Object *gdi_file_face(Handle dc) {
    return wxe_fixed_size(dc) ? dw_fixed_face() : NULL;
}

unsigned wxe_fixed_data(uint32_t tag, uint32_t offset, void *out, unsigned count) {
    DwSfnt *f = dw_sfnt(dw_fixed_face());
    if (!f) return UINT32_MAX;
    SfTable t = tag ? sf_table(f, tag) : sf_whole(f);
    if (!t.size || offset > t.size) return UINT32_MAX;
    unsigned left = t.size - offset;
    if (!out) return left;
    if (count > left) count = left;
    if (count) __builtin_memcpy(out, sf_bytes(f, t, offset, count), count);
    return count;
}

// ExtTextOutW with ETO_GLYPH_INDEX needs Unicode for the anyOS text host.
// Cache one round-tripping character per glyph. The installed cmap uses
// format 12, where a group describes consecutive glyphs and characters.
static unsigned fixed_codepoint(const DwSfnt *f, unsigned id) {
    static uint32_t *published;
    if (!id || id >= f->count) return 0;
    uint32_t *map = __atomic_load_n(&published, __ATOMIC_ACQUIRE);
    if (map) return map[id];
    map = HeapAlloc(GetProcessHeap(), 8, f->count * sizeof *map);
    if (!map) return 0;
    if (f->format == 12) {
        SfTable t = f->chars;
        unsigned n = sf_u32(f, t, 12), next = 32;
        for (unsigned i = 0; i < n && i < t.size / 12; ++i) {
            unsigned at = 16 + i * 12;
            unsigned start = sf_u32(f, t, at), end = sf_u32(f, t, at + 4);
            unsigned first = sf_u32(f, t, at + 8);
            if (end < next || start > end || end > 0x10ffff || first >= f->count) continue;
            for (unsigned cp = start > next ? start : next; cp <= end; ++cp) {
                unsigned glyph = first + cp - start;
                if (glyph >= f->count) break;
                if (!map[glyph]) map[glyph] = cp;
            }
            next = end + 1;
        }
    } else {
        for (unsigned cp = 32; cp <= 0xffff; ++cp) {
            unsigned glyph = sf_glyph_index(f, cp);
            if (glyph && !map[glyph]) map[glyph] = cp;
        }
    }
    uint32_t *first = NULL;
    if (!__atomic_compare_exchange_n(&published, &first, map, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        HeapFree(GetProcessHeap(), 0, map);
        map = first;
    }
    return map[id];
}
