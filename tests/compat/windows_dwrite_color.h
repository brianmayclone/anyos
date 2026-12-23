// SPDX-License-Identifier: MIT
// Fonts by path and layered color fonts. The test font is the installed font
// with one color glyph, written to a file and opened the way programs do it.
IMPORT uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int DeleteFileW(const uint16_t *);
typedef struct {
    D2Object *face;
    float size;
    unsigned count;
    const uint16_t *ids;
    const float *advances;
    const void *offsets;
    unsigned sideways, level;
} TestRun;
typedef struct { TestRun run; const void *description; float x, y, color[4]; uint16_t entry; } TestColorRun;

static unsigned be16(const uint8_t *p) { return p[0] << 8 | p[1]; }
static unsigned be32(const uint8_t *p) { return be16(p) << 16 | be16(p + 2); }
static void put16(uint8_t *p, unsigned v) { p[0] = v >> 8; p[1] = v; }
static void put32(uint8_t *p, unsigned v) { put16(p, v >> 16); put16(p + 2, v); }
// Adds COLR and CPAL to a font in a buffer with room for 128 more bytes.
static unsigned color_font(uint8_t *out, const uint8_t *in, unsigned size, const uint16_t *glyphs) {
    unsigned tables = be16(in + 4), head = 12 + tables * 16, at = 0;
    unsigned colr = (size + 32 + 3) & ~3u, cpal = colr + 28;
    memcpy(out, in, 12);
    put16(out + 4, tables + 2);
    uint8_t *row = out + 12;
    for (unsigned i = 0; i <= tables; ++i) {
        const uint8_t *next = in + 12 + i * 16;
        if (!at && (i == tables || be32(next) > 0x434f4c52)) {
            put32(row, 0x434f4c52); put32(row + 4, 0); put32(row + 8, colr); put32(row + 12, 28);
            put32(row + 16, 0x4350414c); put32(row + 20, 0); put32(row + 24, cpal); put32(row + 28, 32);
            row += 32;
            at = 1;
        }
        if (i == tables) break;
        memcpy(row, next, 16);
        put32(row + 8, be32(next + 8) + 32);
        row += 16;
    }
    memcpy(out + head + 32, in + head, size - head);
    // One glyph of two layers: palette entry 1, then the color of the text.
    static const uint16_t words[] = {0, 1, 0, 14, 0, 20, 2, 0, 0, 2, 0, 1, 0, 0xffff,
                                     0, 2, 2, 4, 0, 16, 0, 2};
    for (unsigned i = 0; i < 22; ++i) put16(out + colr + i * 2, words[i]);
    put16(out + colr + 14, glyphs[0]);
    put16(out + colr + 20, glyphs[1]);
    put16(out + colr + 24, glyphs[2]);
    static const uint8_t colors[] = {0, 0, 0, 255,  0, 0, 255, 255,  1, 2, 3, 4,  255, 0, 0, 51}; // BGRA
    memcpy(out + cpal + 16, colors, 16);
    return cpal + 32;
}
static int color_is(const float *c, float r, float g, float b, float a) {
    return close_to(c[0], r) && close_to(c[1], g) && close_to(c[2], b) && close_to(c[3], a);
}
static unsigned test_color_font(D2Object *f, D2Object *installed) {
    static const unsigned local_id[] = {0xb2d9f3ec,0x4a11c9fe,0x62d8eca2,0xa2c0f708};
    const uint16_t *path = L"C:\\Windows\\Temp\\anyos-color.ttf";
    D2Object *file, *source, *local, *in, *face, *runs;
    const void *data, *key;
    void *context;
    uint64_t size;
    unsigned n = 1, cp[] = {'A', 'B', 'C', 'D', 'E'};
    uint16_t glyph[5], text[64];
    if (D2_FN(installed, 11, unsigned, const unsigned *, unsigned, uint16_t *)(installed, cp, 5, glyph) ||
        D2_FN(installed, 30, int)(installed) || D2_FN(installed, 31, unsigned)(installed) ||
        D2_FN(installed, 4, unsigned, unsigned *, D2Object **)(installed, &n, &file) ||
        D2_FN(file, 3, unsigned, const void **, unsigned *)(file, &key, &n) ||
        D2_FN(file, 4, unsigned, D2Object **)(file, &source) ||
        D2_FN(source, 3, unsigned, const void *, unsigned, D2Object **)(source, key, n, &in) ||
        D2_FN(in, 5, unsigned, uint64_t *)(in, &size) ||
        D2_FN(in, 3, unsigned, const void **, uint64_t, uint64_t, void **)(in, &data, 0, size, &context)) return 60;
    uint8_t *copy = HeapAlloc(GetProcessHeap(), 8, size + 128);
    if (!copy) return 61;
    unsigned total = color_font(copy, data, size, glyph + 1), done = 0;
    D2_FN(in, 4, void, void *)(in, context);
    D2_DROP(in); D2_DROP(source); D2_DROP(file);
    uintptr_t h = CreateFileW(path, 0x40000000, 0, NULL, 2, 0, 0);
    if (h == ~(uintptr_t)0 || !WriteFile(h, copy, total, &done, NULL) || done != total || !CloseHandle(h)) return 62;

    unsigned (*open)(D2Object *, const uint16_t *, const uint64_t *, D2Object **) =
        D2_FN(f, 7, unsigned, const uint16_t *, const uint64_t *, D2Object **);
    uint64_t old = 1, bytes;
    int ok;
    unsigned type, kind;
    file = (void *)1;
    if (open(f, L"C:\\Windows\\Temp\\anyos-missing.ttf", NULL, &file) != 0x88985003 || file) return 63;
    // A reference with another write time stands for a file that is gone.
    if (open(f, path, &old, &file) ||
        !D2_FN(file, 5, unsigned, int *, unsigned *, unsigned *, unsigned *)(file, &ok, &type, &kind, &n) ||
        D2_DROP(file)) return 64;
    if (open(f, path, NULL, &file) || D2_FN(file, 3, unsigned, const void **, unsigned *)(file, &key, &n) ||
        D2_FN(file, 4, unsigned, D2Object **)(file, &source) || D2_QUERY(source, local_id, &local) ||
        D2_FN(local, 4, unsigned, const void *, unsigned, unsigned *)(local, key, n, &type) || type != 31 ||
        D2_FN(local, 5, unsigned, const void *, unsigned, uint16_t *, unsigned)(local, key, n, text, 31) != 0x8007007a ||
        D2_FN(local, 5, unsigned, const void *, unsigned, uint16_t *, unsigned)(local, key, n, text, 32) ||
        D2_FN(local, 6, unsigned, const void *, unsigned, uint64_t *)(local, key, n, &old) || old < 2) return 65;
    for (unsigned i = 0; i < 32; ++i) if (text[i] != path[i]) return 66;
    if (D2_FN(source, 3, unsigned, const void *, unsigned, D2Object **)(source, key, n, &in) ||
        D2_FN(in, 5, unsigned, uint64_t *)(in, &bytes) || bytes != total ||
        !D2_FN(in, 3, unsigned, const void **, uint64_t, uint64_t, void **)(in, &data, 1, total, &context) || data ||
        D2_FN(in, 3, unsigned, const void **, uint64_t, uint64_t, void **)(in, &data, 0, total, &context)) return 67;
    for (unsigned i = 0; i < total; ++i) if (((const uint8_t *)data)[i] != copy[i]) return 68;
    D2_FN(in, 4, void, void *)(in, context);
    if (D2_DROP(in)) return 69;
    D2_DROP(local); D2_DROP(source);
    HeapFree(GetProcessHeap(), 0, copy);

    float color[2][4];
    if (D2_FN(f, 9, unsigned, unsigned, unsigned, D2Object **, unsigned, unsigned, D2Object **)
            (f, 1, 1, &file, 0, 0, &face) || !D2_FN(face, 30, int)(face) || D2_FN(face, 31, unsigned)(face) != 2 ||
        D2_FN(face, 32, unsigned)(face) != 2 ||
        D2_FN(face, 33, unsigned, unsigned, unsigned, unsigned, void *)(face, 0, 0, 2, color) ||
        !color_is(color[0], 0, 0, 0, 1) || !color_is(color[1], 1, 0, 0, 1) ||
        D2_FN(face, 33, unsigned, unsigned, unsigned, unsigned, void *)(face, 1, 1, 1, color) ||
        !color_is(color[0], 0, 0, 1, .2f) ||
        D2_FN(face, 33, unsigned, unsigned, unsigned, unsigned, void *)(face, 0, 1, 2, color) != 0x80070057 ||
        D2_FN(face, 33, unsigned, unsigned, unsigned, unsigned, void *)(face, 2, 0, 1, color) != 0x8898500c) return 70;
    // Two plain glyphs, the color glyph and a plain glyph.
    const uint16_t ids[] = {glyph[0], glyph[4], glyph[1], glyph[0]};
    const float advances[] = {10, 20, 30, 40};
    TestRun run = {face, 16, 4, ids, advances, NULL, 0, 0};
#define COLORS(r, palette) D2_FN(f, 28, unsigned, float, float, const TestRun *, const void *, unsigned, const void *, \
        unsigned, D2Object **)(f, 5, 7, r, NULL, 0, NULL, palette, &runs)
    TestRun plain = {face, 16, 2, ids, advances, NULL, 0, 0}, other = run;
    other.face = installed;
    if (COLORS(&plain, 0) != 0x8898500c || runs || COLORS(&other, 0) != 0x8898500c || COLORS(&run, 2) != 0x8898500c ||
        COLORS(&run, 0)) return 71;
    static const struct { unsigned count; float x; uint16_t entry; } want[] = {
        {2, 5, 0xffff}, {1, 35, 1}, {1, 35, 0xffff}, {1, 65, 0xffff}
    };
    const uint16_t first[] = {glyph[0], glyph[2], glyph[3], glyph[0]};
    for (unsigned i = 0; i < 4; ++i) {
        const TestColorRun *c;
        if (D2_FN(runs, 3, unsigned, int *)(runs, &ok) || !ok ||
            D2_FN(runs, 4, unsigned, const TestColorRun **)(runs, &c) || c->run.count != want[i].count ||
            c->x != want[i].x || c->y != 7 || c->entry != want[i].entry || c->run.ids[0] != first[i] ||
            c->run.face != face || (i == 1 && !color_is(c->color, 1, 0, 0, 1))) return 72 + i;
    }
    if (D2_FN(runs, 3, unsigned, int *)(runs, &ok) || ok || D2_DROP(runs) || D2_DROP(face) || D2_DROP(file)) return 76;
    return DeleteFileW(path) ? 0 : 77;
}
