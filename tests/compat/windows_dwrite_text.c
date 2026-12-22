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
    ExitProcess(status);
}
