#include "letters.h"
#include <stdatomic.h>

enum { LARGEST = 96, MOST = 1 << 20 }; // pixels along a side, bytes for each font
struct Letters { atomic_int users; pthread_mutex_t lock; size_t slots, count, bytes; const Letter **all; };

static Letters *letters_new(void) { Letters *l = calloc(1, sizeof *l); l->users = 1; pthread_mutex_init(&l->lock, NULL); l->slots = 256; l->all = calloc(l->slots, sizeof *l->all); return l; }
void letters_give(Letters *l) {
  if (!l || atomic_fetch_sub(&l->users, 1) != 1) return;
  for (size_t i = 0; i < l->slots; i++) free((void *)l->all[i]);
  free(l->all); pthread_mutex_destroy(&l->lock); free(l);
}
// Full ones are left to those who still paint with them, and the font starts again.
Letters *letters_take(CGFontRef f) {
  Letters *old = NULL; pthread_mutex_lock(&f->lock);
  if (f->letters && f->letters->bytes > MOST) { old = f->letters; f->letters = NULL; }
  if (!f->letters) f->letters = letters_new();
  Letters *l = f->letters; atomic_fetch_add(&l->users, 1); pthread_mutex_unlock(&f->lock); letters_give(old); return l;
}

static uint64_t bits(double v) { uint64_t u; memcpy(&u, &v, sizeof u); return u; }
static size_t place(const LetterKey *k) {
  uint64_t h = bits(k->a) ^ bits(k->d) * 3 ^ bits(k->b) * 5 ^ bits(k->c) * 7; h ^= h >> 32;
  h = (h ^ ((uint64_t)k->glyph << 4 | (uint64_t)k->x << 2 | k->y)) * 0x9E3779B97F4A7C15u; return (size_t)(h >> 32);
}
static bool same(const LetterKey *a, const LetterKey *b) { return a->glyph == b->glyph && a->x == b->x && a->y == b->y && a->a == b->a && a->d == b->d && a->b == b->b && a->c == b->c; }

static void keep_row(void *info, int y, int x0, int x1, const uint8_t *cover) {
  Letter *l = info; uint8_t *to = l->cover + (size_t)(y - l->box.y0) * (size_t)(l->box.x1 - l->box.x0) + (x0 - l->box.x0);
  if (cover) memcpy(to, cover, (size_t)(x1 - x0)); else memset(to, 255, (size_t)(x1 - x0));
}
static const Letter *letter_new(CGFontRef f, const LetterKey *k) {
  CGPathRef p = _MXEFontPath(f, k->glyph); Box b = {0, 0, 0, 0}; CGAffineTransform m = {k->a, k->b, k->c, k->d, k->x / 4.0, k->y / 4.0};
  if (!CGPathIsEmpty(p)) {
    CGRect r = CGRectApplyAffineTransform(CGPathGetBoundingBox(p), m); if (!(r.size.width <= LARGEST && r.size.height <= LARGEST && fabs(r.origin.x) < 1e6 && fabs(r.origin.y) < 1e6)) return NULL;
    b = (Box){(int)floor(r.origin.x), (int)floor(r.origin.y), (int)ceil(CGRectGetMaxX(r)), (int)ceil(CGRectGetMaxY(r))};
  }
  Letter *l = calloc(1, sizeof *l + (size_t)(b.x1 - b.x0) * (size_t)(b.y1 - b.y0)); l->key = *k; l->box = b; if (box_empty(b)) return l;
  Lines s; lines_flatten(&s, p, &m, 0.02); raster(&s, false, true, b, keep_row, l); lines_free(&s); return l;
}
const Letter *letters_find(Letters *l, CGFontRef f, const LetterKey *k) {
  pthread_mutex_lock(&l->lock); size_t i = place(k) & (l->slots - 1);
  while (l->all[i] && !same(&l->all[i]->key, k)) i = (i + 1) & (l->slots - 1);
  const Letter *e = l->all[i];
  if (!e && (e = letter_new(f, k))) {
    l->all[i] = e; l->bytes += sizeof *e + (size_t)(e->box.x1 - e->box.x0) * (size_t)(e->box.y1 - e->box.y0) + 32;
    if (++l->count * 2 > l->slots) {
      size_t n = l->slots * 2; const Letter **all = calloc(n, sizeof *all);
      for (size_t j = 0; j < l->slots; j++) if (l->all[j]) { size_t at = place(&l->all[j]->key) & (n - 1); while (all[at]) at = (at + 1) & (n - 1); all[at] = l->all[j]; }
      free(l->all); l->all = all; l->slots = n;
    }
  }
  pthread_mutex_unlock(&l->lock); return e;
}
