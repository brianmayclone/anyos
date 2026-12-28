// SPDX-License-Identifier: MIT
// DirectWrite text analysis, font fallback and font factories without a window.
// Exit code 0, or the number of the failed step.
#include <stdint.h>
#include <stddef.h>
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(unsigned);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);
void *memset(void *p, int c, size_t n) { uint8_t *b = p; while (n--) *b++ = (uint8_t)c; return p; }
void *memcpy(void *p, const void *q, size_t n) { uint8_t *b = p; const uint8_t *a = q; while (n--) *b++ = *a++; return p; }
int _fltused;
typedef struct { void **v; } D2Object;
#define D2_FN(o, slot, result, ...) ((result (*)(D2Object *, ##__VA_ARGS__))(o)->v[slot])
#define D2_DROP(o) D2_FN(o, 2, unsigned)(o)
#define D2_QUERY(o, id, result) D2_FN(o, 0, unsigned, const void *, D2Object **)(o, id, result)
#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wmissing-field-initializers"
#define D2_BEGIN(o) D2_FN(o, 48, void)(o)
#define D2_END(o, a, b) D2_FN(o, 49, unsigned, uint64_t *, uint64_t *)(o, a, b)
#include "windows_dwrite.h"

typedef struct { uint16_t script; unsigned shapes; } Script;
typedef struct { unsigned pos, len, a, b; } Run;
static const uint16_t *sample;
static unsigned sample_len, direction, piece, used;
static Run runs[16];
static uint8_t breaks[64];
static unsigned src_text(D2Object *o, unsigned pos, const uint16_t **text, unsigned *n) {
    (void)o;
    *text = pos < sample_len ? sample + pos : NULL;
    *n = pos < sample_len ? sample_len - pos : 0;
    if (piece && *n > piece) *n = piece; // sources may hand out text in parts
    return 0;
}
static unsigned src_direction(D2Object *o) { (void)o; return direction; }
static unsigned put(unsigned pos, unsigned len, unsigned a, unsigned b) {
    if (used == 16) return 0x80004005;
    runs[used++] = (Run){pos, len, a, b};
    return 0;
}
static unsigned sink_script(D2Object *o, unsigned pos, unsigned len, const Script *s) {
    (void)o;
    return put(pos, len, s->script, s->shapes);
}
static unsigned sink_breaks(D2Object *o, unsigned pos, unsigned len, const uint8_t *b) {
    (void)o;
    if (pos + len > sizeof breaks) return 0x80004005;
    for (unsigned i = 0; i < len; i++) breaks[pos + i] = b[i];
    return 0;
}
static unsigned sink_bidi(D2Object *o, unsigned pos, unsigned len, uint8_t embedding, uint8_t level) {
    (void)o;
    return put(pos, len, embedding, level);
}
static void *source_methods[] = {0, 0, 0, src_text, 0, src_direction};
static void *sink_methods[] = {0, 0, 0, sink_script, sink_breaks, sink_bidi};
static D2Object source = {source_methods}, sink = {sink_methods};
static int analyze(D2Object *a, unsigned slot, const uint16_t *text, unsigned rtl) {
    sample = text;
    for (sample_len = 0; text[sample_len]; sample_len++) {}
    direction = rtl;
    used = 0;
    return !D2_FN(a, slot, unsigned, D2Object *, unsigned, unsigned, D2Object *)(a, &source, 0, sample_len, &sink);
}
static int is_run(unsigned i, unsigned pos, unsigned len, unsigned a, unsigned b) {
    return i < used && runs[i].pos == pos && runs[i].len == len && runs[i].a == a && runs[i].b == b;
}
static int close_to(float a, float b) { return a - b < .01f && b - a < .01f; }

static unsigned test_analysis(D2Object *a) {
    for (piece = 0; piece < 3; piece += 2) {
        // Latin, Greek, Hebrew; blanks stay with the script before them.
        if (!analyze(a, 3, L"(ab) \u03b1\u03b2 \u05d0\n", 0) || used != 4 || runs[0].pos || runs[0].len != 5 ||
            runs[1].pos != 5 || runs[1].len != 3 || runs[2].len != 1 || !is_run(3, 9, 1, runs[2].a, 1)) return 10;
        // The digits of a right-to-left run are two levels deep.
        if (!analyze(a, 4, L"ab \u05d0\u05d1 12", 0) || used != 3 || !is_run(0, 0, 3, 0, 0) ||
            !is_run(1, 3, 3, 0, 1) || !is_run(2, 6, 2, 0, 2)) return 11;
        if (!analyze(a, 4, L"ab ", 1) || used != 2 || !is_run(0, 0, 2, 1, 2) || !is_run(1, 2, 1, 1, 1)) return 12;
        // a b SP c LF, soft hyphen, surrogate pair
        if (!analyze(a, 6, L"ab c\nd\u00ade\U0001f600", 0) || breaks[0] != (2 | 2 << 2) || breaks[1] != (2 | 2 << 2) ||
            breaks[2] != (2 | 1 << 2 | 0x10) || breaks[3] != (1 | 2 << 2) || breaks[4] != (2 | 3 << 2 | 0x10) ||
            breaks[5] != (3 | 2 << 2) || breaks[6] != (2 | 1 << 2 | 0x20) || breaks[8] != (1 | 2 << 2) ||
            breaks[9] != (2 | 1 << 2)) return 13;
    }
    return 0;
}
typedef struct { float advance, ascender; } Offset;
typedef struct { float least, most, squeeze; unsigned flags; } Chance;
#define GLYPHS(text, len, rtl, room) D2_FN(a, 7, unsigned, const uint16_t *, unsigned, D2Object *, int, int, \
    const Script *, const uint16_t *, D2Object *, const void *, const unsigned *, unsigned, unsigned, uint16_t *, \
    uint16_t *, uint16_t *, uint16_t *, unsigned *)(a, text, len, face, 0, rtl, &script, NULL, NULL, NULL, NULL, 0, \
    room, map, tp, ids, gp, &n)
static unsigned test_glyphs(D2Object *a, D2Object *face) {
    Script script = {1, 0};
    uint16_t map[8], tp[8], ids[8], gp[8], want[2];
    unsigned n = 9, cp[] = {'A', ')'};
    if (D2_FN(face, 11, unsigned, const unsigned *, unsigned, uint16_t *)(face, cp, 2, want)) return 20;
    // A, combining acute, blank, B
    const uint16_t *text = L"A\u0301 B";
    if (GLYPHS(text, 4, 0, 3) != 0x8007007a || GLYPHS(text, 4, 0, 8) || n != 4 || ids[0] != want[0] ||
        map[0] || map[1] || map[2] != 2 || map[3] != 3 || !(gp[0] & 0x10) || (gp[1] & 0x30) != 0x20 ||
        (tp[0] & 1) || !(tp[2] & 1) || !(tp[1] & 4)) return 21;
    float adv[8], out[8];
    Offset off[8], moved[8];
    uint8_t metrics[28];
    if (D2_FN(a, 8, unsigned, const uint16_t *, const uint16_t *, uint16_t *, unsigned, const uint16_t *,
              const uint16_t *, unsigned, D2Object *, float, int, int, const Script *, const uint16_t *,
              const void *, const unsigned *, unsigned, float *, Offset *)
            (a, text, map, tp, 4, ids, gp, n, face, 20.f, 0, 0, &script, NULL, NULL, NULL, 0, adv, off) ||
        D2_FN(face, 10, unsigned, const uint16_t *, unsigned, void *, int)(face, ids, 1, metrics, 0) ||
        !close_to(adv[0], ((int *)metrics)[1] * 20.f / 2048) || adv[1] || !(adv[2] > 0) || off[0].advance)
        return 22;
    if (D2_FN(a, 10, unsigned, float, float, float, unsigned, unsigned, const uint16_t *, const float *,
              const Offset *, const uint16_t *, float *, Offset *)
            (a, 1.f, 2.f, 0.f, 4, n, map, adv, off, gp, out, moved) || !close_to(out[0], adv[0] + 1) ||
        !close_to(out[1], 2) || !close_to(moved[0].advance, 1) || !close_to(out[3], adv[3] + 3)) return 23;
    Chance chance[8];
    float width = 0, sum = 0;
    for (unsigned i = 0; i < n; i++) width += adv[i];
    if (D2_FN(a, 16, unsigned, D2Object *, float, Script, unsigned, unsigned, const uint16_t *, const uint16_t *,
              const uint16_t *, Chance *)(a, face, 20.f, script, 4, n, text, map, gp, chance) ||
        D2_FN(a, 17, unsigned, float, unsigned, const Chance *, const float *, const Offset *, float *, Offset *)
            (a, width + 5, n, chance, adv, off, out, moved) || !close_to(out[2], adv[2] + 5)) return 24;
    if (D2_FN(a, 17, unsigned, float, unsigned, const Chance *, const float *, const Offset *, float *, Offset *)
            (a, width + 40, n, chance, adv, off, out, moved)) return 25;
    for (unsigned i = 0; i < n; i++) sum += out[i];
    if (!close_to(sum, width + 40)) return 26;
    // Brackets are mirrored in right-to-left runs.
    if (GLYPHS(L"(", 1, 1, 8) || n != 1 || ids[0] != want[1]) return 27;
    unsigned info[5], read;
    int simple;
    if (D2_FN(a, 14, unsigned, Script, unsigned *)(a, script, info) || info[0] != 0x6e74614c || info[1] != 215) return 28;
    if (D2_FN(a, 15, unsigned, const uint16_t *, unsigned, D2Object *, int *, unsigned *, uint16_t *)
            (a, L"Ab\u05d0", 3, face, &simple, &read, ids) || !simple || read != 2 || ids[0] != want[0]) return 29;
    return 0;
}
// A font from a loader of the program: the same bytes as the installed font,
// so that both readers of the format have to agree on every glyph.
typedef struct { D2Object base; const uint8_t *data; uint64_t size; int opened; unsigned refs; } Memory;
static unsigned mem_query(D2Object *o, const void *id, D2Object **out) { (void)id; *out = o; return 0; }
static unsigned mem_add(Memory *m) { return ++m->refs; }
static unsigned mem_drop(Memory *m) { return --m->refs; }
static unsigned mem_open(Memory *m, const unsigned *key, unsigned n, D2Object **out);
static unsigned mem_read(Memory *m, const void **out, uint64_t at, uint64_t n, void **context) {
    if (at > m->size || n > m->size - at) return 0x80004005;
    *out = m->data + at;
    *context = m;
    m->opened++;
    return 0;
}
static void mem_close(Memory *m, void *context) { if (context == m) m->opened--; }
static unsigned mem_size(Memory *m, uint64_t *out) { *out = m->size; return 0; }
static unsigned mem_time(Memory *m, uint64_t *out) { (void)m; *out = 5; return 0; }
static void *loader_methods[] = {mem_query, mem_add, mem_drop, mem_open};
static void *stream_methods[] = {mem_query, mem_add, mem_drop, mem_read, mem_close, mem_size, mem_time};
static Memory loader = {{loader_methods}, 0, 0, 0, 1}, stream = {{stream_methods}, 0, 0, 0, 1};
static unsigned mem_open(Memory *m, const unsigned *key, unsigned n, D2Object **out) {
    if (m != &loader || n != 4 || *key != 77) return 0x80070057;
    stream.refs++;
    *out = &stream.base;
    return 0;
}
static DwTestPoint drawn[4096];
static unsigned points;
static void rec_begin(D2Object *o, DwTestPoint p, unsigned hollow) { (void)o; (void)hollow; if (points < 4096) drawn[points++] = p; }
static void rec_lines(D2Object *o, const DwTestPoint *p, unsigned n) { while (n--) rec_begin(o, *p++, 0); }
static void rec_curves(D2Object *o, const DwTestPoint *p, unsigned n) { rec_lines(o, p, n * 3); }
static void rec_one(D2Object *o, unsigned n) { (void)o; (void)n; }
static void *rec_methods[] = {0, 0, 0, rec_one, rec_one, rec_begin, rec_lines, rec_curves, rec_one, 0};
static unsigned glyph_outline(D2Object *face, uint16_t id) {
    D2Object sink = {rec_methods};
    points = 0;
    return D2_FN(face, 14, unsigned, float, const uint16_t *, const float *, const void *, unsigned, int, int,
                 D2Object *)(face, 2048, &id, NULL, NULL, 1, 0, 0, &sink);
}
static unsigned test_file_face(D2Object *f, D2Object *installed) {
    static const unsigned face1[] = {0xa71efdb4,0x48389fdb,0xc3cf90ad,0xaf3d8cbe};
    static const unsigned face3[] = {0xd37d7598,0x422209be,0x812036a2,0xf2c11c34};
    static DwTestPoint expected[4096];
    const unsigned key = 77;
    D2Object *file, *source, *in, *ref, *again, *face, *other, *names;
    const void *data, *id;
    void *context;
    unsigned n = 1, type, kind;
    int ok;
    if (D2_FN(installed, 4, unsigned, unsigned *, D2Object **)(installed, &n, &file) ||
        D2_FN(file, 3, unsigned, const void **, unsigned *)(file, &id, &n) ||
        D2_FN(file, 4, unsigned, D2Object **)(file, &source) ||
        D2_FN(source, 3, unsigned, const void *, unsigned, D2Object **)(source, id, n, &in) ||
        D2_FN(in, 5, unsigned, uint64_t *)(in, &stream.size) ||
        D2_FN(in, 3, unsigned, const void **, uint64_t, uint64_t, void **)(in, &data, 0, stream.size, &context))
        return 40;
    D2_DROP(file);
    uint8_t *copy = HeapAlloc(GetProcessHeap(), 0, stream.size);
    if (!copy) return 41;
    memcpy(copy, data, stream.size);
    stream.data = copy;
    if (!D2_FN(f, 8, unsigned, const void *, unsigned, D2Object *, D2Object **)(f, &key, 4, &loader.base, &file) ||
        D2_FN(f, 13, unsigned, D2Object *)(f, &loader.base) ||
        D2_FN(f, 8, unsigned, const void *, unsigned, D2Object *, D2Object **)(f, &key, 4, &loader.base, &file) ||
        D2_FN(file, 5, unsigned, int *, unsigned *, unsigned *, unsigned *)(file, &ok, &type, &kind, &n) ||
        !ok || type != 2 || kind != 1 || n != 1) return 42;
    if (D2_FN(f, 33, unsigned, D2Object *, unsigned, unsigned, D2Object **)(f, file, 0, 0, &ref) ||
        D2_FN(f, 33, unsigned, D2Object *, unsigned, unsigned, D2Object **)(f, file, 0, 0, &again) ||
        !D2_FN(ref, 5, int, D2Object *)(ref, again) || D2_DROP(again) ||
        D2_FN(ref, 12, unsigned)(ref) != 2 || D2_FN(ref, 10, uint64_t)(ref) != stream.size ||
        D2_FN(ref, 3, unsigned, D2Object **)(ref, &face) || D2_QUERY(face, face1, &other) || D2_DROP(other) != 1 ||
        D2_QUERY(face, face3, &other) || D2_DROP(other) != 1 || stream.opened != 1) return 43;
    if (D2_FN(face, 3, unsigned)(face) != 1 || D2_FN(face, 5, unsigned)(face) ||
        D2_FN(face, 37, unsigned)(face) != 400 || D2_FN(face, 38, unsigned)(face) != 5 ||
        D2_FN(face, 39, unsigned)(face) || D2_FN(face, 40, unsigned, D2Object **)(face, &names) ||
        D2_FN(names, 7, unsigned, unsigned, unsigned *)(names, 0, &n) || n != 5) return 44;
    uint16_t text[16];
    if (D2_FN(names, 8, unsigned, unsigned, uint16_t *, unsigned)(names, 0, text, 16) || text[0] != 'I' ||
        text[4] != 'r' || text[5] || D2_DROP(names)) return 45;
    int16_t have[10], want[10];
    D2_FN(face, 8, void, int16_t *)(face, have);
    D2_FN(installed, 8, void, int16_t *)(installed, want);
    for (unsigned i = 0; i < 10; ++i) if (have[i] != want[i]) return 46;
    unsigned count = D2_FN(face, 9, uint16_t)(face);
    if (count != D2_FN(installed, 9, uint16_t)(installed)) return 47;
    for (unsigned cp = 0; cp < 0x20000; ++cp) {
        uint16_t a, b;
        if (D2_FN(face, 11, unsigned, const unsigned *, unsigned, uint16_t *)(face, &cp, 1, &a) ||
            D2_FN(installed, 11, unsigned, const unsigned *, unsigned, uint16_t *)(installed, &cp, 1, &b) || a != b)
            return 48;
    }
    for (unsigned i = 0; i < count; ++i) {
        uint16_t glyph = i;
        int a[7], b[7];
        if (D2_FN(face, 10, unsigned, const uint16_t *, unsigned, void *, int)(face, &glyph, 1, a, 0) ||
            D2_FN(installed, 10, unsigned, const uint16_t *, unsigned, void *, int)(installed, &glyph, 1, b, 0)) return 49;
        for (unsigned j = 0; j < 7; ++j) if (a[j] != b[j]) return 50;
        if (glyph_outline(installed, glyph)) return 51;
        unsigned total = points;
        memcpy(expected, drawn, total * sizeof *drawn);
        if (glyph_outline(face, glyph) || points != total) return 52;
        for (unsigned j = 0; j < total; ++j) {
            float x = drawn[j].x - expected[j].x, y = drawn[j].y - expected[j].y;
            if (x > 1.01f || x < -1.01f || y > 1.01f || y < -1.01f) return 53;
        }
    }
    // Damaged fonts are refused or drawn wrongly, but never read out of bounds.
    unsigned seed = 1;
    for (unsigned round = 0; round < 40; ++round) {
        for (unsigned i = 0; i < 400; ++i) {
            seed = seed * 1103515245 + 12345;
            unsigned at = (seed >> 8) % (round & 1 ? 4096 : (unsigned)stream.size);
            copy[at] = seed >> 24;
        }
        if (D2_FN(ref, 3, unsigned, D2Object **)(ref, &other)) continue;
        n = D2_FN(other, 9, uint16_t)(other);
        for (unsigned i = 0; i < n; i += 7) glyph_outline(other, i);
        for (unsigned cp = 0; cp < 0x3000; ++cp) D2_FN(other, 43, int, unsigned)(other, cp);
        D2_DROP(other);
        memcpy(copy, data, stream.size);
    }
    memcpy(copy, data, stream.size);
    stream.size /= 2;
    if (!D2_FN(ref, 3, unsigned, D2Object **)(ref, &other)) D2_DROP(other);
    D2_FN(in, 4, void, void *)(in, context);
    D2_DROP(in);
    D2_DROP(source);
    if (D2_DROP(ref) || D2_DROP(face) || D2_DROP(file) || stream.opened || stream.refs != 1 ||
        D2_FN(f, 14, unsigned, D2Object *)(f, &loader.base) || loader.refs != 1) return 54;
    return HeapFree(GetProcessHeap(), 0, copy) ? 0 : 55;
}
#include "windows_dwrite_color.h"
// A format keeps the font collection of the program, and so does its layout.
static unsigned collection_refs = 1;
static unsigned collection_add(D2Object *o) { (void)o; return ++collection_refs; }
static unsigned collection_drop(D2Object *o) { (void)o; return --collection_refs; }
static unsigned test_collection(D2Object *f) {
    static void *methods[] = {0, collection_add, collection_drop};
    static D2Object own = {methods};
    static const uint16_t family[] = L"Segoe UI Semibold", locale[] = L"en-us";
    D2Object *format, *layout, *fonts, *system;
#define FORMAT(collection) D2_FN(f, 15, unsigned, const uint16_t *, D2Object *, unsigned, unsigned, unsigned, \
        float, const uint16_t *, D2Object **)(f, family, collection, 600, 0, 5, 12.f, locale, &format)
    if (FORMAT(&own) || collection_refs != 2) return 90;
    if (D2_FN(format, 19, unsigned, D2Object **)(format, &fonts) || fonts != &own || collection_refs != 3) return 91;
    D2_DROP(fonts);
    if (D2_FN(f, 18, unsigned, const uint16_t *, unsigned, D2Object *, float, float, D2Object **)
            (f, family, 5, format, 100, 20, &layout) || collection_refs != 3) return 92;
    D2_DROP(format);
    if (D2_FN(layout, 19, unsigned, D2Object **)(layout, &fonts) || fonts != &own || collection_refs != 3) return 93;
    D2_DROP(fonts);
    D2_DROP(layout);
    if (collection_refs != 1) return 94;
    // Without a collection the format uses the one of the system.
    if (FORMAT(NULL) || D2_FN(format, 19, unsigned, D2Object **)(format, &fonts) ||
        D2_FN(f, 3, unsigned, D2Object **, int)(f, &system, 0) || fonts != system) return 95;
#undef FORMAT
    D2_DROP(system);
    D2_DROP(fonts);
    D2_DROP(format);
    return 0;
}
// IDWriteGdiInterop between LOGFONTW, fonts and faces.
typedef struct { int size[4], weight; uint8_t style[8]; uint16_t name[32]; } LogFont;
static unsigned test_logfont(D2Object *f, D2Object *face) {
    static const uint16_t *const known[] = {L"Segoe UI", L"Segoe UI Semibold", L"inter"};
    D2Object *gdi, *font, *made;
    LogFont lf, back;
    int installed = 0;
    if (D2_FN(f, 17, unsigned, D2Object **)(f, &gdi)) return 100;
    for (unsigned k = 0; k < 3; k++) {
        memset(&lf, 0, sizeof lf);
        lf.size[0] = -14;
        lf.weight = 600;
        for (unsigned i = 0; known[k][i]; i++) lf.name[i] = known[k][i];
        font = made = NULL;
        if (D2_FN(gdi, 3, unsigned, const LogFont *, D2Object **)(gdi, &lf, &font) || !font ||
            D2_FN(font, 13, unsigned, D2Object **)(font, &made) || made != face) return 101 + k;
        D2_DROP(made);
        memset(&back, 0x5a, sizeof back);
        if (D2_FN(gdi, 4, unsigned, D2Object *, LogFont *, int *)(gdi, font, &back, &installed) || !installed ||
            back.size[0] || back.weight != 400 || back.style[3] != 1 || back.name[0] != (k == 2 ? 'I' : 'S') || back.name[k == 2 ? 5 : 8]) return 104;
        D2_DROP(font);
    }
    memset(&back, 0x5a, sizeof back);
    if (D2_FN(gdi, 5, unsigned, D2Object *, LogFont *)(gdi, face, &back) ||
        back.weight != 400 || back.name[0] != 'I' || back.name[5]) return 105;
    // A name without a terminator and a family that is not installed.
    for (unsigned i = 0; i < 32; i++) lf.name[i] = 'x';
    if (D2_FN(gdi, 3, unsigned, const LogFont *, D2Object **)(gdi, &lf, &font) != 0x88985002 || font ||
        D2_FN(gdi, 3, unsigned, const LogFont *, D2Object **)(gdi, NULL, &font) != 0x80070057) return 106;
    // IDWriteGdiInterop1
    static const unsigned id1[] = {0x4556be70,0x4f703abd,0x1742be90,0x15f5a680};
    D2Object *gdi1, *set, *match, *collection;
    unsigned sign[6];
    if (D2_QUERY(gdi, id1, &gdi1)) return 107;
    if (D2_FN(gdi1, 8, unsigned, const LogFont *, D2Object *, D2Object **)(gdi1, &lf, NULL, &font) != 0x88985002) return 108;
    memset(lf.name, 0, sizeof lf.name);
    for (unsigned i = 0; known[1][i]; i++) lf.name[i] = known[1][i];
    if (D2_FN(f, 3, unsigned, D2Object **, int)(f, &collection, 0)) return 109;
    for (unsigned k = 0; k < 2; k++) {
        if (D2_FN(gdi1, 8, unsigned, const LogFont *, D2Object *, D2Object **)(gdi1, &lf, k ? collection : NULL, &font)) return 109;
        for (unsigned slot = 9; slot < 11; slot++) {
            memset(sign, 0, sizeof sign);
            if (D2_FN(gdi1, slot, unsigned, D2Object *, unsigned *)(gdi1, k ? font : face, sign) ||
                sign[0] != 0xe0000aff || sign[4] != 0x19f) return 110;
        }
        D2_DROP(font);
    }
    D2_DROP(collection);
    if (D2_FN(f, 35, unsigned, D2Object **)(f, &set) ||
        D2_FN(gdi1, 11, unsigned, const LogFont *, D2Object *, D2Object **)(gdi1, &lf, set, &match) ||
        D2_FN(match, 3, unsigned)(match) != 1) return 111;
    D2_DROP(match);
    lf.name[0] = 'x';
    if (D2_FN(gdi1, 11, unsigned, const LogFont *, D2Object *, D2Object **)(gdi1, &lf, set, &match) ||
        D2_FN(match, 3, unsigned)(match)) return 112;
    D2_DROP(match);
    D2_DROP(set);
    D2_DROP(gdi1);
    D2_DROP(gdi);
    return 0;
}
// IDWriteFont1 to 3 answer like the face of the font.
static unsigned test_font3(D2Object *f, D2Object *face) {
    static const unsigned id1[] = {0xacd16696,0x4f5d8c14,0x3ffe7e87,0x3827d3c1};
    static const unsigned id3[] = {0x29748ed6,0x4a6a8c9c,0x12d90bbe,0x448953e8};
    D2Object *fonts, *family, *base, *font, *other, *reference;
    int16_t a[24], b[24];
    uint8_t panose[2][10];
    unsigned ranges[2], count = 0, more = 0;
    if (D2_FN(f, 3, unsigned, D2Object **, int)(f, &fonts, 0) ||
        D2_FN(fonts, 4, unsigned, unsigned, D2Object **)(fonts, 0, &family) ||
        D2_FN(family, 7, unsigned, unsigned, unsigned, unsigned, D2Object **)(family, 600, 5, 0, &base)) return 130;
    if (D2_QUERY(base, id1, &font)) return 131;
    D2_DROP(font);
    if (D2_QUERY(base, id3, &font)) return 132;
    memset(a, 0, sizeof a);
    memset(b, 0, sizeof b);
    D2_FN(font, 14, void, int16_t *)(font, a);
    D2_FN(face, 18, void, int16_t *)(face, b);
    for (unsigned i = 0; i < 24; i++) if (a[i] != b[i]) return 133;
    if (a[0] != 2048) return 133;
    D2_FN(font, 15, void, uint8_t *)(font, panose[0]);
    D2_FN(face, 36, void, uint8_t *)(face, panose[1]);
    for (unsigned i = 0; i < 10; i++) if (panose[0][i] != panose[1][i]) return 134;
    if (D2_FN(font, 16, unsigned, unsigned, unsigned *, unsigned *)(font, 1, ranges, &count) != 0x8007007a ||
        D2_FN(face, 21, unsigned, unsigned, unsigned *, unsigned *)(face, 0, NULL, &more) != 0x8007007a ||
        count < 2 || count != more) return 135;
    if (D2_FN(font, 17, int)(font) || D2_FN(font, 18, int)(font)) return 136;
    if (D2_FN(font, 19, unsigned, D2Object **)(font, &other)) return 137;
    D2_DROP(other);
    if (!D2_FN(font, 20, int, D2Object *)(font, base) || D2_FN(font, 20, int, D2Object *)(font, NULL)) return 138;
    if (D2_FN(font, 21, unsigned, D2Object **)(font, &reference)) return 139;
    D2_DROP(reference);
    if (!D2_FN(font, 22, int, unsigned)(font, 'A') || D2_FN(font, 22, int, unsigned)(font, 0x10ffff) ||
        D2_FN(font, 23, unsigned)(font) != 2) return 140;
    D2_DROP(font);
    D2_DROP(base);
    D2_DROP(family);
    D2_DROP(fonts);
    return 0;
}
typedef struct { unsigned tag, value; } Feature;
typedef struct { unsigned first, length; } Range;
// Typography belongs to ranges, which later calls divide or replace.
static unsigned test_typography(D2Object *f) {
    D2Object *format, *layout, *a, *b, *got;
    Feature read;
    Range where;
    if (D2_FN(f, 16, unsigned, D2Object **)(f, &a) || D2_FN(f, 16, unsigned, D2Object **)(f, &b)) return 120;
    for (unsigned i = 0; i < 6; i++)
        if (D2_FN(a, 3, unsigned, Feature)(a, (Feature){0x6e72656b + i, i})) return 121; // "kern"
    if (D2_FN(a, 4, unsigned)(a) != 6 || D2_FN(b, 4, unsigned)(b) ||
        D2_FN(a, 5, unsigned, unsigned, Feature *)(a, 5, &read) || read.tag != 0x6e72656b + 5 || read.value != 5 ||
        D2_FN(a, 5, unsigned, unsigned, Feature *)(a, 6, &read) != 0x80070057) return 122;
    if (D2_FN(f, 15, unsigned, const uint16_t *, D2Object *, unsigned, unsigned, unsigned, float, const uint16_t *, D2Object **)
            (f, u"Segoe UI", NULL, 400, 0, 5, 14, u"en-us", &format) ||
        D2_FN(f, 18, unsigned, const uint16_t *, unsigned, D2Object *, float, float, D2Object **)
            (f, u"0123456789", 10, format, 200, 50, &layout)) return 123;
    D2_DROP(format);
    if (D2_FN(layout, 55, unsigned, unsigned, D2Object **, Range *)(layout, 3, &got, &where) || got ||
        where.first || where.length != UINT32_MAX) return 124;
    if (D2_FN(layout, 40, unsigned, D2Object *, Range)(layout, a, (Range){0, 10}) ||
        D2_FN(layout, 40, unsigned, D2Object *, Range)(layout, b, (Range){2, 3}) ||
        D2_FN(layout, 40, unsigned, D2Object *, Range)(layout, NULL, (Range){7, UINT32_MAX})) return 125;
    D2_DROP(a);
    D2_DROP(b);
    static const Range ranges[] = {{0, 2}, {2, 3}, {5, 2}, {7, UINT32_MAX - 7}};
    static const uint8_t at[] = {0, 0, 1, 1, 1, 2, 2, 3, 3, 3};
    for (unsigned i = 0; i < 10; i++) {
        const Range *r = ranges + at[i];
        if (D2_FN(layout, 55, unsigned, unsigned, D2Object **, Range *)(layout, i, &got, &where) ||
            where.first != r->first || where.length != r->length || !got != (at[i] == 3)) return 126;
        if (!got) continue;
        if (D2_FN(got, 4, unsigned)(got) != (at[i] == 1 ? 0u : 6u)) return 127;
        D2_DROP(got);
    }
    D2_DROP(layout);
    return 0;
}
void mainCRTStartup(void) {
    static const unsigned factory[] = {0xb859ee5a,0x4b5bd838,0xdc1ae8a2,0x48db937d};
    static const unsigned analyzer1[] = {0x80dad800,0x4e83e21f,0xccbfce96,0x7cdb00e5};
    unsigned (*make)(unsigned, const void *, D2Object **) =
        GetProcAddress(LoadLibraryA("dwrite.dll"), "DWriteCreateFactory");
    D2Object *f = NULL, *a = NULL, *fonts, *family, *font, *face = NULL;
    if (!make || make(0, factory, &f)) ExitProcess(1);
    if (!test_dw_factory3(f)) ExitProcess(2);
    if (!test_dw_factory2(f)) ExitProcess(3);
    if (D2_FN(f, 21, unsigned, D2Object **)(f, &font) || D2_QUERY(font, analyzer1, &a) || a != font ||
        D2_DROP(font) != 1 || D2_FN(f, 3, unsigned, D2Object **, int)(f, &fonts, 0) ||
        D2_FN(fonts, 4, unsigned, unsigned, D2Object **)(fonts, 0, &family) ||
        D2_FN(family, 5, unsigned, unsigned, D2Object **)(family, 0, &font) ||
        D2_FN(font, 13, unsigned, D2Object **)(font, &face)) ExitProcess(4);
    unsigned status = test_analysis(a);
    if (!status) status = test_glyphs(a, face);
    if (!status) status = test_file_face(f, face);
    if (!status) status = test_color_font(f, face);
    if (!status) status = test_collection(f);
    if (!status) status = test_logfont(f, face);
    if (!status) status = test_font3(f, face);
    if (!status) status = test_typography(f);
    ExitProcess(status);
}
