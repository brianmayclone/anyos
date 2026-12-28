// SPDX-License-Identifier: MIT
// EnumFontFamilies, EnumFonts and the ANSI variants for PE32+, on top of
// EnumFontFamiliesExW. PE32 has them in shapes32.h.
#include "dispatcher.h"
typedef struct {
    int height, width, escapement, orientation, weight;
    uint8_t bytes[8]; // italic to pitch, charset is number 3
    u16 face[32], full[64], style[32], script[32];
} FamilyW; // ENUMLOGFONTEXW
typedef struct {
    int numbers[5];
    uint8_t bytes[8];
    char face[32], full[64], style[32], script[32];
} FamilyA;
typedef struct { int numbers[11]; u16 first, last, fallback, space; uint8_t bytes[5]; u32 more[10]; } MetricsW; // NEWTEXTMETRICEXW
typedef struct { int numbers[11]; uint8_t first, last, fallback, space, bytes[5]; u32 more[10]; } MetricsA;
_Static_assert(sizeof(FamilyW) == 348 && sizeof(FamilyA) == 188 && sizeof(MetricsW) == 100 && sizeof(MetricsA) == 96, "ABI");
typedef int (*Visit)(const void *, const void *, u32, uintptr_t);
int EnumFontFamiliesExW(uintptr_t, const FamilyW *, void *, uintptr_t, u32);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

typedef struct { Visit visit; uintptr_t data; int ansi, once, last; } Walk;
static uint8_t narrow_unit(u16 c) { return c < 256 ? (uint8_t)c : 255; }
static int step(const FamilyW *f, const MetricsW *m, u32 type, Walk *w) {
    int result;
    if (w->ansi) {
        FamilyA a = {0};
        MetricsA n = {0};
        __builtin_memcpy(&a, f, offsetof(FamilyA, face));
        const u16 *const from[] = {f->face, f->full, f->style, f->script};
        char *const to[] = {a.face, a.full, a.style, a.script};
        for (int i = 0; i < 4; ++i) WideCharToMultiByte(0, 0, from[i], -1, to[i], i == 1 ? 64 : 32, NULL, NULL);
        __builtin_memcpy(n.numbers, m->numbers, sizeof n.numbers);
        n.first = narrow_unit(m->first), n.last = narrow_unit(m->last);
        n.fallback = narrow_unit(m->fallback), n.space = narrow_unit(m->space);
        __builtin_memcpy(n.bytes, m->bytes, sizeof n.bytes);
        __builtin_memcpy(n.more, m->more, sizeof n.more);
        result = w->visit(&a, &n, type, w->data);
    } else result = w->visit(f, m, type, w->data);
    // A named legacy request omits the per-script repeats of ExW.
    if (w->once) { w->last = result; return 0; }
    return result;
}
static int walk(uintptr_t dc, const void *face, uint8_t charset, Visit visit, uintptr_t data, int ansi, int extended) {
    FamilyW query = {0};
    if (!visit) return 0;
    query.bytes[3] = charset;
    if (face && ansi) {
        if (!MultiByteToWideChar(0, 0, face, -1, query.face, 32)) return 1; // no family has such a long name
    } else if (face) for (int i = 0; i < 31 && ((const u16 *)face)[i]; ++i) query.face[i] = ((const u16 *)face)[i];
    Walk w = {visit, data, ansi, !extended && query.face[0], 0};
    const int result = EnumFontFamiliesExW(dc, &query, step, (uintptr_t)&w, 0);
    return w.once ? w.last : result;
}
#define EXPORT __declspec(dllexport)
EXPORT int EnumFontFamiliesW(uintptr_t dc, const u16 *face, Visit visit, uintptr_t data) { return walk(dc, face, 1, visit, data, 0, 0); }
EXPORT int EnumFontFamiliesA(uintptr_t dc, const char *face, Visit visit, uintptr_t data) { return walk(dc, face, 1, visit, data, 1, 0); }
EXPORT int EnumFontsW(uintptr_t dc, const u16 *face, Visit visit, uintptr_t data) { return walk(dc, face, 1, visit, data, 0, 0); }
EXPORT int EnumFontsA(uintptr_t dc, const char *face, Visit visit, uintptr_t data) { return walk(dc, face, 1, visit, data, 1, 0); }
EXPORT int EnumFontFamiliesExA(uintptr_t dc, const FamilyA *query, Visit visit, uintptr_t data, u32 flags) {
    return query && !flags ? walk(dc, query->face, query->bytes[3], visit, data, 1, 1) : 0;
}
