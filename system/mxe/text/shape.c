// OpenType layout: GSUB replaces glyphs, GPOS moves them. Fonts come with
// documents, so all reads are checked and the work per text is limited.
#include "shape.h"

typedef struct { const uint8_t *p; size_t n; } T;
static inline uint32_t u16(T t, size_t at) { return at + 2 <= t.n ? (uint32_t)t.p[at] << 8 | t.p[at + 1] : 0; }
static inline int s16(T t, size_t at) { return (int16_t)u16(t, at); }
static inline uint32_t u32(T t, size_t at) { return u16(t, at) << 16 | u16(t, at + 2); }
static T font_table(CGFontRef f, uint32_t tag) { T t = {NULL, 0}; t.p = _MXEFontTable(f, tag, &t.n); if (!t.p) t.n = 0; return t; }

enum { INIT = 1, MEDI = 2, FINA = 4, ISOL = 8, ANY = 0x80 };
#define DEEPEST 8
#define LONGEST 64
typedef struct { T t, gdef; Glyphs *b; bool pos; size_t classes, attach, sets; long budget; int depth; uint32_t flag, set, value; } S;

static int coverage(T t, size_t at, uint32_t g) {
  uint32_t f = u16(t, at), lo = 0, hi = u16(t, at + 2);
  while (lo < hi) {
    uint32_t m = (lo + hi) / 2;
    if (f == 1) { uint32_t v = u16(t, at + 4 + 2 * m); if (v == g) return (int)m; if (v < g) lo = m + 1; else hi = m; }
    else if (f == 2) { size_t r = at + 4 + 6 * m; if (g < u16(t, r)) hi = m; else if (g > u16(t, r + 2)) lo = m + 1; else return (int)(u16(t, r + 4) + g - u16(t, r)); }
    else return -1;
  }
  return -1;
}
static uint32_t class_of(T t, size_t at, uint32_t g) {
  if (!at) return 0; uint32_t f = u16(t, at); if (f == 1) { uint32_t a = u16(t, at + 2); return g >= a && g - a < u16(t, at + 4) ? u16(t, at + 6 + 2 * (g - a)) : 0; } if (f != 2) return 0;
  uint32_t lo = 0, hi = u16(t, at + 2); while (lo < hi) { uint32_t m = (lo + hi) / 2; size_t r = at + 4 + 6 * m; if (g < u16(t, r)) hi = m; else if (g > u16(t, r + 2)) lo = m + 1; else return u16(t, r + 4); } return 0;
}
static bool is_mark(S *s, size_t i) { return class_of(s->gdef, s->classes, s->b->v[i].g) == 3; }
static bool skipped(S *s, size_t i) {
  uint32_t f = s->flag, g = s->b->v[i].g; if (g == kCGFontIndexInvalid) return true; if (!(f & 0xFF1E)) return false; uint32_t c = class_of(s->gdef, s->classes, g);
  if ((c == 1 && f & 2) || (c == 2 && f & 4) || (c == 3 && f & 8)) return true; if (c != 3) return false;
  if (f & 0x10) return !s->sets || s->set >= u16(s->gdef, s->sets + 2) || coverage(s->gdef, s->sets + u32(s->gdef, s->sets + 4 + 4 * s->set), g) < 0;
  return f >> 8 && class_of(s->gdef, s->attach, g) != f >> 8;
}
#define NONE SIZE_MAX
static size_t after(S *s, size_t i) { for (i++; i < s->b->n; i++) { s->budget--; if (!skipped(s, i)) return i; } return NONE; }
static size_t before(S *s, size_t i) { while (i--) { s->budget--; if (!skipped(s, i)) return i; } return NONE; }

void glyphs_insert(Glyphs *b, size_t at, size_t n) {
  if (b->n + n > b->room) { b->room = (b->n + n) * 2; b->v = realloc(b->v, b->room * sizeof *b->v); }
  memmove(b->v + at + n, b->v + at, (b->n - at) * sizeof *b->v); b->n += n; memset(b->v + at, 0, n * sizeof *b->v);
}
static void drop(Glyphs *b, size_t at) { memmove(b->v + at, b->v + at + 1, (b->n - at - 1) * sizeof *b->v); b->n--; }

static bool apply(S *s, uint32_t lookup, size_t i, size_t *end);

// ---- rules that look at the glyphs around

typedef enum { GLYPH, CLASS, COVERAGE } Kind;
static bool fits(S *s, Kind k, size_t list, size_t data, uint32_t j, size_t i) {
  uint32_t v = u16(s->t, list + 2 * j), g = s->b->v[i].g; return k == GLYPH ? v == g : k == CLASS ? class_of(s->t, data, g) == v : coverage(s->t, data + v, g) >= 0;
}
static bool around(S *s, size_t i, Kind k, size_t in, uint32_t n, size_t din, size_t back, uint32_t nb, size_t db, size_t ahead, uint32_t na, size_t da, size_t records, uint32_t nr, size_t *end) {
  size_t at[LONGEST], j = i; if (!n || n > LONGEST) return false; at[0] = i;
  for (uint32_t q = 1; q < n; q++) { if ((j = after(s, j)) == NONE || !fits(s, k, in, din, q - 1, j)) return false; at[q] = j; }
  size_t last = j; for (uint32_t q = 0; q < na; q++) if ((j = after(s, j)) == NONE || !fits(s, k, ahead, da, q, j)) return false;
  j = i; for (uint32_t q = 0; q < nb; q++) if ((j = before(s, j)) == NONE || !fits(s, k, back, db, q, j)) return false;
  *end = last + 1;
  for (uint32_t q = 0; q < nr && s->budget > 0; q++) {
    uint32_t which = u16(s->t, records + 4 * q); if (which >= n || at[which] >= s->b->n) continue; size_t old = s->b->n, unused; if (!apply(s, u16(s->t, records + 4 * q + 2), at[which], &unused)) continue;
    // What comes behind has moved.
    if (s->b->n >= old) { size_t d = s->b->n - old; for (uint32_t r = which + 1; r < n; r++) at[r] += d; *end += d; }
    else { size_t d = old - s->b->n; for (uint32_t r = which + 1; r < n; r++) at[r] = at[r] >= at[which] + d ? at[r] - d : at[which]; *end = *end >= i + 1 + d ? *end - d : i + 1; }
  }
  if (*end > s->b->n) *end = s->b->n; return true;
}
static bool context(S *s, size_t st, bool chained, size_t i, size_t *end) {
  T t = s->t; uint32_t f = u16(t, st), g = s->b->v[i].g;
  if (f == 3) {
    size_t p = st + 2; uint32_t nb = 0, na = 0, n; size_t back = 0, ahead = 0, in; if (chained) { nb = u16(t, p); back = p + 2; p = back + 2 * nb; n = u16(t, p); in = p + 2; p = in + 2 * n; na = u16(t, p); ahead = p + 2; p = ahead + 2 * na; uint32_t nr = u16(t, p); p += 2; return n && coverage(t, st + u16(t, in), g) >= 0 && around(s, i, COVERAGE, in + 2, n, st, back, nb, st, ahead, na, st, p, nr, end); }
    n = u16(t, p); uint32_t nr = u16(t, p + 2); in = p + 4; return n && coverage(t, st + u16(t, in), g) >= 0 && around(s, i, COVERAGE, in + 2, n, st, 0, 0, 0, 0, 0, 0, in + 2 * n, nr, end);
  }
  if (f != 1 && f != 2) return false; int c = coverage(t, st + u16(t, st + 2), g); if (c < 0) return false; size_t db = 0, din = 0, da = 0, head = 4; uint32_t which = (uint32_t)c;
  if (f == 2) { if (chained) { db = st + u16(t, st + 4); din = st + u16(t, st + 6); da = st + u16(t, st + 8); head = 10; } else { din = st + u16(t, st + 4); head = 6; } which = class_of(t, din, g); }
  if (which >= u16(t, st + head)) return false; uint32_t o = u16(t, st + head + 2 + 2 * which); if (!o) return false; size_t set = st + o; Kind k = f == 1 ? GLYPH : CLASS;
  for (uint32_t r = 0, m = u16(t, set); r < m && s->budget > 0; r++) {
    size_t p = set + u16(t, set + 2 + 2 * r); s->budget--; if (chained) { uint32_t nb = u16(t, p); size_t back = p + 2; p = back + 2 * nb; uint32_t n = u16(t, p); size_t in = p + 2; p = in + 2 * (n ? n - 1 : 0); uint32_t na = u16(t, p); size_t ahead = p + 2; p = ahead + 2 * na; if (around(s, i, k, in, n, din, back, nb, db, ahead, na, da, p + 2, u16(t, p), end)) return true; }
    else { uint32_t n = u16(t, p); size_t in = p + 4; if (around(s, i, k, in, n, din, 0, 0, 0, 0, 0, 0, in + 2 * (n ? n - 1 : 0), u16(t, p + 2), end)) return true; }
  }
  return false;
}

// ---- GSUB

static bool substitute(S *s, uint32_t type, size_t st, size_t i, size_t *end) {
  T t = s->t; Glyph *v = s->b->v + i; if (type == 5 || type == 6) return context(s, st, type == 6, i, end); int c = coverage(t, st + u16(t, st + 2), v->g); if (c < 0) return false; *end = i + 1;
  switch (type) {
    case 1: if (u16(t, st) == 1) v->g = (CGGlyph)(v->g + u16(t, st + 4)); else { if ((uint32_t)c >= u16(t, st + 4)) return false; v->g = (CGGlyph)u16(t, st + 6 + 2 * (size_t)c); } return true;
    case 2: {
      if ((uint32_t)c >= u16(t, st + 4)) return false; size_t q = st + u16(t, st + 6 + 2 * (size_t)c); uint32_t n = u16(t, q); if (q + 2 + 2 * (size_t)n > t.n || s->b->n + n > 1u << 24) return false; if (!n) { drop(s->b, i); *end = i; return true; }
      Glyph old = *v; if (n > 1) glyphs_insert(s->b, i + 1, n - 1); s->budget -= n; for (uint32_t k = 0; k < n; k++) { s->b->v[i + k] = old; s->b->v[i + k].g = (CGGlyph)u16(t, q + 2 + 2 * k); } *end = i + n; return true;
    }
    case 3: { if ((uint32_t)c >= u16(t, st + 4)) return false; size_t q = st + u16(t, st + 6 + 2 * (size_t)c); uint32_t k = s->value ? s->value - 1 : 0; if (k >= u16(t, q)) return false; v->g = (CGGlyph)u16(t, q + 2 + 2 * k); return true; }
    case 4: {
      if ((uint32_t)c >= u16(t, st + 4)) return false; size_t q = st + u16(t, st + 6 + 2 * (size_t)c);
      for (uint32_t k = 0, m = u16(t, q); k < m && s->budget > 0; k++) {
        size_t l = q + u16(t, q + 2 + 2 * k), at[LONGEST], j = i; uint32_t n = u16(t, l + 2), p = 1; s->budget--; if (!n || n > LONGEST) continue; at[0] = i;
        for (; p < n; p++) { if ((j = after(s, j)) == NONE || s->b->v[j].g != u16(t, l + 4 + 2 * (p - 1))) break; at[p] = j; } if (p < n) continue;
        // Marks between the parts stay behind the ligature and know their part.
        for (uint32_t r = 0; r + 1 < n; r++) for (size_t x = at[r] + 1; x < at[r + 1]; x++) s->b->v[x].part = (uint8_t)(r + 1);
        for (size_t x = at[n - 1] + 1; x < s->b->n && is_mark(s, x); x++) s->b->v[x].part = (uint8_t)n;
        for (uint32_t r = 1; r < n; r++) if (s->b->v[at[r]].at < s->b->v[i].at) s->b->v[i].at = s->b->v[at[r]].at;
        s->b->v[i].g = (CGGlyph)u16(t, l); s->b->v[i].parts = (uint8_t)n; for (uint32_t r = n; --r;) drop(s->b, at[r]); return true;
      }
      return false;
    }
  }
  return false;
}

// ---- GPOS

static size_t value_size(uint32_t f) { return 2 * (size_t)__builtin_popcount(f & 0xFF); }
static void value(S *s, size_t at, uint32_t f, Glyph *v) { if (f & 1) { v->dx += s16(s->t, at); at += 2; } if (f & 2) { v->dy += s16(s->t, at); at += 2; } if (f & 4) v->advance += s16(s->t, at); }
static bool attach(S *s, size_t i, size_t j, size_t mark, size_t base) {
  T t = s->t; Glyph *v = s->b->v + i; v->dx = s16(t, base + 2) - s16(t, mark + 2); v->dy = s16(t, base + 4) - s16(t, mark + 4); v->attach = (int)(i - j); return true;
}
static bool place(S *s, uint32_t type, size_t st, size_t i, size_t *end) {
  T t = s->t; Glyph *v = s->b->v + i; if (type == 7 || type == 8) return context(s, st, type == 8, i, end); if (type != 1 && type != 2 && type != 4 && type != 5 && type != 6) return false;
  int c = coverage(t, st + u16(t, st + 2), v->g); if (c < 0) return false; *end = i + 1;
  if (type == 1) { uint32_t f = u16(t, st + 4); if (u16(t, st) == 1) value(s, st + 6, f, v); else { if ((uint32_t)c >= u16(t, st + 6)) return false; value(s, st + 8 + (size_t)c * value_size(f), f, v); } return true; }
  if (type == 2) {
    size_t j = after(s, i); if (j == NONE) return false; Glyph *w = s->b->v + j; uint32_t f = u16(t, st + 4), h = u16(t, st + 6); size_t a = value_size(f), b = value_size(h), r;
    if (u16(t, st) == 1) {
      if ((uint32_t)c >= u16(t, st + 8)) return false; size_t q = st + u16(t, st + 10 + 2 * (size_t)c); uint32_t lo = 0, hi = u16(t, q), found = UINT32_MAX;
      while (lo < hi) { uint32_t m = (lo + hi) / 2, g = u16(t, q + 2 + m * (2 + a + b)); if (g == w->g) { found = m; break; } if (g < w->g) lo = m + 1; else hi = m; }
      if (found == UINT32_MAX) return false; r = q + 4 + found * (2 + a + b);
    } else if (u16(t, st) == 2) { uint32_t x = class_of(t, st + u16(t, st + 8), v->g), y = class_of(t, st + u16(t, st + 10), w->g), m = u16(t, st + 14); if (x >= u16(t, st + 12) || y >= m) return false; r = st + 16 + ((size_t)x * m + y) * (a + b); } else return false;
    value(s, r, f, v); value(s, r + a, h, w); *end = h ? j + 1 : j; return true;
  }
  // A mark goes onto the letter, ligature or mark before it.
  size_t j; if (type == 6) { j = before(s, i); if (j == NONE || !is_mark(s, j)) return false; } else { for (j = i; j-- > 0 && is_mark(s, j);) s->budget--; if (j == NONE) return false; }
  int b = coverage(t, st + u16(t, st + 4), s->b->v[j].g); uint32_t classes = u16(t, st + 6); size_t marks = st + u16(t, st + 8), bases = st + u16(t, st + 10); if (b < 0 || (uint32_t)c >= u16(t, marks) || (uint32_t)b >= u16(t, bases)) return false;
  uint32_t k = u16(t, marks + 2 + 4 * (size_t)c); size_t mark = marks + u16(t, marks + 4 + 4 * (size_t)c), row = bases, o; if (k >= classes) return false;
  if (type == 5) { row = bases + u16(t, bases + 2 + 2 * (size_t)b); uint32_t n = u16(t, row), part = v->part ? v->part : n; if (!n) return false; if (part > n) part = n; o = u16(t, row + 2 + 2 * ((size_t)(part - 1) * classes + k)); }
  else o = u16(t, row + 2 + 2 * ((size_t)b * classes + k));
  return o && attach(s, i, j, mark, row + o);
}

static bool apply(S *s, uint32_t lookup, size_t i, size_t *end) {
  T t = s->t; size_t list = u16(t, 8), o = list + u16(t, list + 2 + 2 * (size_t)lookup); if (lookup >= u16(t, list) || s->depth >= DEEPEST || i >= s->b->n) return false;
  uint32_t type = u16(t, o), n = u16(t, o + 4), flag = s->flag, set = s->set; bool done = false; s->flag = u16(t, o + 2); s->set = u16(t, o + 6 + 2 * (size_t)n); s->depth++;
  if (!skipped(s, i)) for (uint32_t k = 0; k < n && !done && s->budget > 0; k++) {
    size_t st = o + u16(t, o + 6 + 2 * k); uint32_t y = type; if (y == (s->pos ? 9 : 7)) { y = u16(t, st + 2); st += u32(t, st + 4); if (st >= t.n) continue; } s->budget--; done = s->pos ? place(s, y, st, i, end) : substitute(s, y, st, i, end);
  }
  s->depth--; s->flag = flag; s->set = set; return done;
}

// ---- which rules to use

// What a font keeps for shaping. It is made once and does not change, except
// that plans are added at the front.
typedef struct { uint32_t lookup, value, mask; } Use;
typedef struct Plan { struct Plan *next; bool pos, kern; uint32_t script; size_t extras, used; Feature *extra; Use *use; } Plan;
// The glyphs that a rule can begin with, as three sets of 64 groups. A glyph
// whose group is missing in one of them is not among them.
typedef struct { uint64_t v[3]; } Sieve;
typedef struct { Sieve *sieves[2]; size_t n[2]; Plan *_Atomic plans; _Atomic int count; } Kept;
static const int shifts[3] = {0, 4, 9};
#define MOST_PLANS 64

static void sieve_add(Sieve *f, uint32_t from, uint32_t to) {
  for (int i = 0; i < 3 && from <= to; i++) { uint32_t a = from >> shifts[i], b = to >> shifts[i]; if (b - a >= 63) f->v[i] = ~0ull; else for (; a <= b; a++) f->v[i] |= 1ull << (a & 63); }
}
static inline bool sieve_has(const Sieve *f, uint32_t g) { return f->v[0] >> (g & 63) & f->v[1] >> (g >> 4 & 63) & f->v[2] >> (g >> 9 & 63) & 1; }
static inline bool sieve_meets(const Sieve *a, const Sieve *b) { return a->v[0] & b->v[0] && a->v[1] & b->v[1] && a->v[2] & b->v[2]; }
static Sieve sieve_of(const Glyphs *b) { Sieve f = {0}; for (size_t i = 0; i < b->n; i++) { uint32_t g = b->v[i].g; f.v[0] |= 1ull << (g & 63); f.v[1] |= 1ull << (g >> 4 & 63); f.v[2] |= 1ull << (g >> 9 & 63); } return f; }
static void sieve_cover(Sieve *f, T t, size_t at) { // see `coverage`
  uint32_t k = u16(t, at), n = u16(t, at + 2); if (k == 1) for (uint32_t i = 0; i < n; i++) { uint32_t g = u16(t, at + 4 + 2 * i); sieve_add(f, g, g); }
  if (k == 2) for (uint32_t i = 0; i < n; i++) sieve_add(f, u16(t, at + 4 + 6 * i), u16(t, at + 6 + 6 * i));
}
// See `apply`, `substitute`, `place` and `context`: where they look for the first glyph.
static Sieve *sieves(T t, bool pos, size_t *n) {
  size_t list = u16(t, 8); *n = u16(t, list); Sieve *all = calloc(*n + 1, sizeof *all); if (!all) { *n = 0; return NULL; } long budget = 1 << 20;
  for (size_t l = 0; l < *n; l++) {
    size_t o = list + u16(t, list + 2 + 2 * l); uint32_t type = u16(t, o), subs = u16(t, o + 4);
    for (uint32_t k = 0; k < subs; k++) {
      if (--budget < 0) { memset(all[l].v, 0xFF, sizeof all[l].v); break; } // no sensible font
      size_t st = o + u16(t, o + 6 + 2 * k); uint32_t y = type; if (y == (pos ? 9 : 7)) { y = u16(t, st + 2); st += u32(t, st + 4); if (st >= t.n) continue; }
      size_t at = st + 2; bool chained = y == (pos ? 8 : 6); if ((chained || y == (pos ? 7 : 5)) && u16(t, st) == 3) at = chained ? st + 6 + 2 * (size_t)u16(t, st + 2) : st + 6;
      size_t cover = st + u16(t, at); budget -= u16(t, cover + 2); sieve_cover(&all[l], t, cover);
    }
  }
  return all;
}
static void kept_free(void *p) { Kept *k = p; free(k->sieves[0]); free(k->sieves[1]); for (Plan *q = k->plans, *next; q; q = next) { next = q->next; free(q->extra); free(q->use); free(q); } free(k); }
static Kept *kept(CGFontRef f) {
  Kept *k = __atomic_load_n(&f->shaping, __ATOMIC_ACQUIRE); if (k) return k; if (!(k = calloc(1, sizeof *k))) return NULL;
  for (int pos = 0; pos < 2; pos++) k->sieves[pos] = sieves(font_table(f, pos ? FTAG('G','P','O','S') : FTAG('G','S','U','B')), pos, &k->n[pos]);
  __atomic_store_n(&f->shaping_free, kept_free, __ATOMIC_RELAXED); void *none = NULL; if (__atomic_compare_exchange_n(&f->shaping, &none, k, false, __ATOMIC_RELEASE, __ATOMIC_ACQUIRE)) return k; kept_free(k); return none;
}
static int by_lookup(const void *a, const void *b) { uint32_t x = ((const Use *)a)->lookup, y = ((const Use *)b)->lookup; return x < y ? -1 : x > y; }
static uint32_t wanted(uint32_t tag, const Feature *extra, size_t n, uint32_t *mask) {
  *mask = ANY; uint32_t v = 0; switch (tag) {
    case FTAG('i','n','i','t'): *mask = INIT; v = 1; break; case FTAG('m','e','d','i'): *mask = MEDI; v = 1; break; case FTAG('f','i','n','a'): *mask = FINA; v = 1; break; case FTAG('i','s','o','l'): *mask = ISOL; v = 1; break;
    case FTAG('c','c','m','p'): case FTAG('l','o','c','l'): case FTAG('r','l','i','g'): case FTAG('l','i','g','a'): case FTAG('c','l','i','g'): case FTAG('c','a','l','t'): case FTAG('r','c','l','t'): case FTAG('k','e','r','n'): case FTAG('m','a','r','k'): case FTAG('m','k','m','k'): v = 1;
  }
  for (size_t i = 0; i < n; i++) if (extra[i].tag == tag) v = extra[i].value; return v;
}
static size_t script_table(T t, uint32_t script) {
  size_t list = u16(t, 4), dflt = 0, latin = 0; if (!list) return 0; for (uint32_t i = 0, n = u16(t, list); i < n; i++) { size_t r = list + 2 + 6 * i, at = list + u16(t, r + 4); uint32_t g = u32(t, r); if (g == script) return at; if (g == FTAG('D','F','L','T')) dflt = at; if (g == FTAG('l','a','t','n')) latin = at; } return dflt ? dflt : latin;
}
// The rules for a script and the wanted features, in the order of the font. A
// rule that several features name is there once.
static void plan(Plan *p, T t) {
  size_t sc = script_table(t, p->script), features = u16(t, 6), lang = sc && u16(t, sc) ? sc + u16(t, sc) : 0; if (!lang || !features) return;
  uint32_t n = u16(t, lang + 4), total = u16(t, features), need = u16(t, lang + 2); Use *use = NULL; size_t used = 0, room = 0, k = 0;
  for (uint32_t i = 0; i <= n; i++) {
    uint32_t f = i < n ? u16(t, lang + 6 + 2 * i) : need, mask, v; if (f >= total) continue; size_t r = features + 2 + 6 * (size_t)f, o = features + u16(t, r + 4); uint32_t name = u32(t, r); v = wanted(name, p->extra, p->extras, &mask); if (i == n && !v) { v = 1; mask = ANY; } if (name == FTAG('k','e','r','n')) p->kern = true; if (!v) continue;
    for (uint32_t j = 0, m = u16(t, o + 2); j < m && used < 4096; j++) { if (used == room) use = realloc(use, (room = room * 2 + 32) * sizeof *use); use[used++] = (Use){u16(t, o + 4 + 2 * j), v, mask}; }
  }
  if (used) qsort(use, used, sizeof *use, by_lookup);
  for (size_t i = 0; i < used; i++) { Use u = use[i]; while (i + 1 < used && use[i + 1].lookup == u.lookup) u.mask |= use[++i].mask; u.value = use[i].value; use[k++] = u; }
  p->use = use; p->used = k;
}
// Returns whether the table has rules for the feature `kern`.
static bool run_table(CGFontRef f, S *s, uint32_t tag, uint32_t script, const Feature *extra, size_t extras) {
  s->t = font_table(f, tag); if (!s->t.n) return false; Kept *k = kept(f); Plan *p = k ? k->plans : NULL, once = {.pos = s->pos, .script = script, .extras = extras, .extra = (Feature *)extra};
  while (p && !(p->pos == s->pos && p->script == script && p->extras == extras && (!extras || !memcmp(p->extra, extra, extras * sizeof *extra)))) p = p->next;
  bool own = false; if (!p) {
    plan(&once, s->t); p = &once; own = true; Plan *q;
    // Two threads may add the same one, which does no harm.
    if (k && k->count < MOST_PLANS && (q = malloc(sizeof *q))) { *q = once; q->extra = NULL; if (extras) { if ((q->extra = malloc(extras * sizeof *extra))) memcpy(q->extra, extra, extras * sizeof *extra); else { free(q); q = NULL; } } if (q) { k->count++; q->next = k->plans; while (!__c11_atomic_compare_exchange_weak(&k->plans, &q->next, q, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {} p = q; own = false; } }
  }
  const Sieve *all = k ? k->sieves[s->pos] : NULL; size_t known = k ? k->n[s->pos] : 0; Sieve text = sieve_of(s->b);
  for (size_t i = 0; i < p->used; i++) {
    const Use *u = p->use + i; const Sieve *can = all && u->lookup < known ? all + u->lookup : NULL; if (can && !sieve_meets(can, &text)) continue; uint32_t mask = u->mask; s->value = u->value; bool changed = false;
    for (size_t k = 0; k < s->b->n && s->budget > 0;) { size_t end; if ((s->b->v[k].mask | ANY) & mask && (!can || sieve_has(can, s->b->v[k].g)) && apply(s, u->lookup, k, &end)) { k = end > k || s->b->n == 0 ? end : k; changed = true; } else k++; s->budget--; }
    if (changed && !s->pos) text = sieve_of(s->b);
  }
  bool kern = p->kern; if (own) free(once.use); return kern;
}
static void old_kerning(CGFontRef f, Glyphs *b) {
  T t = font_table(f, FTAG('k','e','r','n')); if (!t.n || u16(t, 0)) return; size_t at = 4;
  for (uint32_t i = 0, n = u16(t, 2); i < n && i < 16; i++) {
    uint32_t len = u16(t, at + 2), cover = u16(t, at + 4), pairs = u16(t, at + 6); if ((cover & 0xFF07) == 1) for (size_t k = 0; k + 1 < b->n; k++) { uint32_t want = (uint32_t)b->v[k].g << 16 | b->v[k + 1].g, lo = 0, hi = pairs; while (lo < hi) { uint32_t m = (lo + hi) / 2, v = u32(t, at + 14 + 6 * (size_t)m); if (v == want) { b->v[k].advance += s16(t, at + 18 + 6 * (size_t)m); break; } if (v < want) lo = m + 1; else hi = m; } }
    if (len < 14) return; at += len;
  }
}
void shape(CGFontRef f, Glyphs *b, uint32_t script, const Feature *extra, size_t extras) {
  S s = {.b = b, .budget = 200000 + 2000 * (long)b->n}; s.gdef = font_table(f, FTAG('G','D','E','F')); if (s.gdef.n) { s.classes = u16(s.gdef, 4); s.attach = u16(s.gdef, 10); if (u32(s.gdef, 0) >= 0x10002) s.sets = u16(s.gdef, 12); }
  run_table(f, &s, FTAG('G','S','U','B'), script, extra, extras);
  for (size_t i = 0; i < b->n; i++) b->v[i].advance = b->v[i].g == kCGFontIndexInvalid || is_mark(&s, i) ? 0 : _MXEFontAdvance(f, b->v[i].g);
  s.pos = true; s.budget = 200000 + 2000 * (long)b->n; uint32_t unused; bool kern = run_table(f, &s, FTAG('G','P','O','S'), script, extra, extras); if (!kern && wanted(FTAG('k','e','r','n'), extra, extras, &unused)) old_kerning(f, b);
}
