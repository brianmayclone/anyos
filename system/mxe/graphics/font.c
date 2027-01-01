// Reads TrueType and OpenType files: characters, widths and outlines. Fonts come
// with documents, so every offset in them is checked.
#include "letters.h"

static inline uint32_t u8(CGFontRef f, size_t at) { return at < f->size ? f->p[at] : 0; }
static inline uint32_t u16(CGFontRef f, size_t at) { return at + 2 <= f->size ? (uint32_t)f->p[at] << 8 | f->p[at + 1] : 0; }
static inline int s16(CGFontRef f, size_t at) { return (int16_t)u16(f, at); }
static inline uint32_t u32(CGFontRef f, size_t at) { return u16(f, at) << 16 | u16(f, at + 2); }
#define TAG(s) ((uint32_t)(s)[0] << 24 | (uint32_t)(s)[1] << 16 | (uint32_t)(s)[2] << 8 | (uint32_t)(s)[3])
const uint8_t *_MXEFontTable(CGFontRef f, uint32_t tag, size_t *size) {
  uint32_t n = u16(f, f->tables + 4); for (uint32_t i = 0; i < n; i++) { size_t r = f->tables + 12 + 16 * i; if (u32(f, r) != tag) continue; size_t at = u32(f, r + 8), len = u32(f, r + 12); if (at >= f->size) return NULL; if (size) *size = MIN2(len, f->size - at); return f->p + at; }
  if (size) *size = 0; return NULL;
}
static uint32_t table(CGFontRef f, const char *tag, uint32_t *size) { size_t n; const uint8_t *p = _MXEFontTable(f, TAG(tag), &n); if (size) *size = (uint32_t)n; return p ? (uint32_t)(p - f->p) : 0; }

static void font_free(CFTypeRef cf) { CGFontRef f = (CGFontRef)cf; if (f->paths) for (int i = 0; i < f->glyphs; i++) CGPathRelease(f->paths[i]); free(f->paths); letters_give(f->letters); if (f->shaping) f->shaping_free(f->shaping); free(f->cff.local); if (f->data) CFRelease(f->data); pthread_mutex_destroy(&f->lock); }
CG_CLASS(CGFont, font_free, NULL, NULL)
CG_COUNT(CGFont, CGFontRef)

// ---- Compact font format

typedef struct { uint32_t count, at, base, size, end; } Index; // `base`: before the first byte of the first item
static Index cff_index(CGFontRef f, uint32_t at) { Index i = {u16(f, at), at + 3, 0, u8(f, at + 2), at + 2}; if (!i.count || i.size < 1 || i.size > 4) { i.count = 0; return i; } i.base = at + 2 + (i.count + 1) * i.size; uint32_t v = 0; for (uint32_t k = 0; k < i.size; k++) v = v << 8 | u8(f, i.at + i.count * i.size + k); i.end = i.base + v; return i; }
static uint32_t cff_item(CGFontRef f, Index i, uint32_t n, uint32_t *size) { *size = 0; if (n >= i.count) return 0; uint32_t a = 0, b = 0; for (uint32_t k = 0; k < i.size; k++) { a = a << 8 | u8(f, i.at + n * i.size + k); b = b << 8 | u8(f, i.at + (n + 1) * i.size + k); } if (b < a || (size_t)i.base + b > f->size) return 0; *size = b - a; return i.base + a; }
// Finds the numbers before an operator of a dictionary.
static int cff_dict(CGFontRef f, uint32_t at, uint32_t size, int op, double *out, int most) {
  double v[48]; int n = 0; uint32_t end = at + size; while (at < end) {
    uint32_t b = u8(f, at++); if (b <= 21) { int o = (int)b; if (b == 12) o = 1200 + (int)u8(f, at++); if (o == op) { n = MIN2(n, most); memcpy(out, v, (size_t)n * sizeof *v); return n; } n = 0; continue; }
    double x = 0; if (b == 28) { x = s16(f, at); at += 2; } else if (b == 29) { x = (int32_t)u32(f, at); at += 4; } else if (b == 30) { char t[40]; int k = 0; for (bool on = true; on && at < end;) { uint32_t c = u8(f, at++); for (int h = 4; h >= 0; h -= 4) { uint32_t d = c >> h & 15; if (d == 15) { on = false; break; } const char *w[] = {".", "E", "E-", "", "-"}; if (k < 36) { if (d < 10) t[k++] = (char)('0' + d); else for (const char *q = w[d - 10]; *q; q++) t[k++] = *q; } } } t[k] = 0; x = strtod(t, NULL); }
    else if (b >= 32 && b <= 246) x = (int)b - 139; else if (b >= 247 && b <= 250) x = ((int)b - 247) * 256 + (int)u8(f, at++) + 108; else if (b >= 251 && b <= 254) x = -((int)b - 251) * 256 - (int)u8(f, at++) - 108; else return 0;
    if (n < 48) v[n++] = x;
  } return 0;
}
static uint32_t local_subrs(CGFontRef f, uint32_t dict, uint32_t size) { double p[2], s; if (cff_dict(f, dict, size, 18, p, 2) != 2 || p[1] < 0 || p[0] < 0) return 0; uint32_t at = f->cff.at + (uint32_t)p[1]; return cff_dict(f, at, (uint32_t)p[0], 19, &s, 1) == 1 ? at + (uint32_t)s : 0; }
static void cff_open(CGFontRef f) {
  uint32_t size, at = table(f, "CFF ", &size), len; if (!at) return; f->cff.at = at; f->cff.size = size; Index names = cff_index(f, at + u8(f, at + 2)), tops = cff_index(f, names.end), strings = cff_index(f, tops.end); f->cff.global = strings.end; uint32_t top = cff_item(f, tops, 0, &len); double v; if (!top || cff_dict(f, top, len, 17, &v, 1) != 1) { f->cff.at = 0; return; } f->cff.chars = at + (uint32_t)v; f->cff.fonts = 1;
  if (cff_dict(f, top, len, 1236, &v, 1) == 1) { Index fonts = cff_index(f, at + (uint32_t)v); f->cff.fonts = (int)MAX2(1u, fonts.count); f->cff.local = calloc((size_t)f->cff.fonts, 4); for (uint32_t i = 0; i < fonts.count; i++) { uint32_t n, d = cff_item(f, fonts, i, &n); if (d) f->cff.local[i] = local_subrs(f, d, n); } if (cff_dict(f, top, len, 1237, &v, 1) == 1) f->cff.local_font = at + (uint32_t)v; }
  else { f->cff.local = calloc(1, 4); f->cff.local[0] = local_subrs(f, top, len); }
}
static int cff_font(CGFontRef f, uint32_t g) { uint32_t at = f->cff.local_font; if (!at) return 0; if (u8(f, at) == 0) return (int)u8(f, at + 1 + g); uint32_t n = u16(f, at + 1), fd = 0; for (uint32_t i = 0; i < n && u16(f, at + 3 + 3 * i) <= g; i++) fd = u8(f, at + 5 + 3 * i); return (int)fd; }
typedef struct { CGFontRef f; CGMutablePathRef p; double v[64], x, y; int n, hints, steps; bool wide, open, done; uint32_t local; } Type2;
static void t_move(Type2 *t, double x, double y) { if (t->open) CGPathCloseSubpath(t->p); t->open = true; CGPathMoveToPoint(t->p, NULL, t->x += x, t->y += y); }
static void t_line(Type2 *t, double x, double y) { CGPathAddLineToPoint(t->p, NULL, t->x += x, t->y += y); }
static void t_curve(Type2 *t, double a, double b, double c, double d, double e, double g) { double x = t->x + a, y = t->y + b, X = x + c, Y = y + d; t->x = X + e; t->y = Y + g; CGPathAddCurveToPoint(t->p, NULL, x, y, X, Y, t->x, t->y); }
static void type2(Type2 *t, uint32_t at, uint32_t size, int depth) {
  CGFontRef f = t->f; uint32_t end = at + size; double *v = t->v; if (depth > 10) return;
#define WIDTH(k) do { if (!t->wide) { t->wide = true; if (t->n > (k)) { memmove(v, v + 1, (size_t)--t->n * sizeof *v); } } } while (0)
  while (at < end && !t->done && ++t->steps < 200000) {
    uint32_t b = u8(f, at++); int n = t->n, i = 0;
    if (b >= 32 || b == 28) { double x; if (b == 28) { x = s16(f, at); at += 2; } else if (b <= 246) x = (int)b - 139; else if (b <= 250) x = ((int)b - 247) * 256 + (int)u8(f, at++) + 108; else if (b <= 254) x = -((int)b - 251) * 256 - (int)u8(f, at++) - 108; else { x = (int32_t)u32(f, at) / 65536.0; at += 4; } if (t->n < 64) v[t->n++] = x; continue; }
    switch (b) {
      case 1: case 3: case 18: case 23: WIDTH(t->n & ~1); t->hints += t->n / 2; break;
      case 19: case 20: WIDTH(t->n & ~1); t->hints += t->n / 2; at += (uint32_t)(t->hints + 7) / 8; break;
      case 21: WIDTH(2); if (t->n >= 2) t_move(t, v[0], v[1]); break; case 22: WIDTH(1); if (t->n) t_move(t, v[0], 0); break; case 4: WIDTH(1); if (t->n) t_move(t, 0, v[0]); break;
      case 5: for (; i + 1 < n; i += 2) t_line(t, v[i], v[i + 1]); break;
      case 6: case 7: for (bool h = b == 6; i < n; i++, h = !h) t_line(t, h ? v[i] : 0, h ? 0 : v[i]); break;
      case 8: for (; i + 5 < n; i += 6) t_curve(t, v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5]); break;
      case 24: for (; i + 7 < n; i += 6) t_curve(t, v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5]); if (i + 1 < n) t_line(t, v[i], v[i + 1]); break;
      case 25: for (; i + 7 < n; i += 2) t_line(t, v[i], v[i + 1]); if (i + 5 < n) t_curve(t, v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5]); break;
      case 26: { double x = 0; if (n & 1) x = v[i++]; for (; i + 3 < n; i += 4, x = 0) t_curve(t, x, v[i], v[i + 1], v[i + 2], 0, v[i + 3]); break; }
      case 27: { double y = 0; if (n & 1) y = v[i++]; for (; i + 3 < n; i += 4, y = 0) t_curve(t, v[i], y, v[i + 1], v[i + 2], v[i + 3], 0); break; }
      case 30: case 31: for (bool h = b == 31; i + 3 < n; i += 4, h = !h) { double last = n - i == 5 ? v[i + 4] : 0; if (h) t_curve(t, v[i], 0, v[i + 1], v[i + 2], last, v[i + 3]); else t_curve(t, 0, v[i], v[i + 1], v[i + 2], v[i + 3], last); } break;
      case 10: case 29: { if (!t->n) break; uint32_t from = b == 29 ? f->cff.global : t->local, len, to; int k = (int)v[--t->n]; if (!from) break; Index s = cff_index(f, from); k += s.count < 1240 ? 107 : s.count < 33900 ? 1131 : 32768; if (k >= 0 && (to = cff_item(f, s, (uint32_t)k, &len))) type2(t, to, len, depth + 1); continue; }
      case 11: return; case 14: t->done = true; return;
      case 12: switch (u8(f, at++)) {
        case 34: if (n >= 7) { t_curve(t, v[0], 0, v[1], v[2], v[3], 0); t_curve(t, v[4], 0, v[5], -v[2], v[6], 0); } break; case 35: if (n >= 12) { t_curve(t, v[0], v[1], v[2], v[3], v[4], v[5]); t_curve(t, v[6], v[7], v[8], v[9], v[10], v[11]); } break;
        case 36: if (n >= 9) { t_curve(t, v[0], v[1], v[2], v[3], v[4], 0); t_curve(t, v[5], 0, v[6], v[7], v[8], -(v[1] + v[3] + v[7])); } break;
        case 37: if (n >= 11) { double x = v[0] + v[2] + v[4] + v[6] + v[8], y = v[1] + v[3] + v[5] + v[7] + v[9]; bool h = fabs(x) > fabs(y); t_curve(t, v[0], v[1], v[2], v[3], v[4], v[5]); t_curve(t, v[6], v[7], v[8], v[9], h ? v[10] : -x, h ? -y : v[10]); } break; default: break; } break;
      default: break;
    }
    t->n = 0;
  }
}

// ---- TrueType outlines

static void glyf(CGFontRef f, uint32_t g, const CGAffineTransform *m, CGMutablePathRef out, int depth, int *budget) {
  if (g >= (uint32_t)f->glyphs || depth > 6 || --*budget < 0) return; uint32_t a = f->long_loca ? u32(f, f->loca + 4 * g) : u16(f, f->loca + 2 * g) * 2, b = f->long_loca ? u32(f, f->loca + 4 * g + 4) : u16(f, f->loca + 2 * g + 2) * 2; if (b <= a || b > f->glyf_size) return; size_t at = (size_t)f->glyf + a, end = (size_t)f->glyf + b; int n = s16(f, at); at += 10;
  if (n < 0) {
    for (uint32_t flags = 0x20; flags & 0x20 && at + 4 <= end;) {
      flags = u16(f, at); uint32_t part = u16(f, at + 2); at += 4; double x, y; if (flags & 1) { x = s16(f, at); y = s16(f, at + 2); at += 4; } else { x = (int8_t)u8(f, at); y = (int8_t)u8(f, at + 1); at += 2; } CGAffineTransform t = {1, 0, 0, 1, flags & 2 ? x : 0, flags & 2 ? y : 0};
      if (flags & 8) { t.a = t.d = s16(f, at) / 16384.0; at += 2; } else if (flags & 0x40) { t.a = s16(f, at) / 16384.0; t.d = s16(f, at + 2) / 16384.0; at += 4; } else if (flags & 0x80) { t.a = s16(f, at) / 16384.0; t.b = s16(f, at + 2) / 16384.0; t.c = s16(f, at + 4) / 16384.0; t.d = s16(f, at + 6) / 16384.0; at += 8; }
      t = CGAffineTransformConcat(t, *m); glyf(f, part, &t, out, depth + 1, budget);
    } return;
  }
  size_t ends = at; at += 2 * (size_t)n; int count = n ? (int)u16(f, at - 2) + 1 : 0; at += 2 + u16(f, at); if (!count || at > end || (size_t)count > (end - at) * 256) return;
  struct P { uint8_t on; int x, y; } *p = calloc((size_t)count, sizeof *p); for (int i = 0; i < count && at < end;) { uint8_t v = (uint8_t)u8(f, at++); int k = v & 8 ? (int)u8(f, at++) + 1 : 1; while (k-- && i < count) p[i++].on = v; }
  int x = 0, y = 0; for (int i = 0; i < count; i++) { uint8_t v = p[i].on; if (v & 2) { int d = (int)u8(f, at++); x += v & 16 ? d : -d; } else if (!(v & 16)) { x += s16(f, at); at += 2; } p[i].x = x; } for (int i = 0; i < count; i++) { uint8_t v = p[i].on; if (v & 4) { int d = (int)u8(f, at++); y += v & 32 ? d : -d; } else if (!(v & 32)) { y += s16(f, at); at += 2; } p[i].y = y; p[i].on = v & 1; }
  for (int c = 0, first = 0; c < n; c++) {
    int last = (int)u16(f, ends + 2 * (size_t)c), k = last - first + 1; if (last >= count) break; if (k < 2) { first = MAX2(first, last + 1); continue; } struct P *q = p + first; first = last + 1;
    // Two points off the curve have one on it halfway between them.
    double sx, sy; int from = 0; if (q[0].on) { sx = q[0].x; sy = q[0].y; from = 1; } else if (q[k - 1].on) { sx = q[k - 1].x; sy = q[k - 1].y; k--; } else { sx = (q[0].x + q[k - 1].x) / 2.0; sy = (q[0].y + q[k - 1].y) / 2.0; }
    CGPathMoveToPoint(out, m, sx, sy); for (int i = from; i < k; i++) { if (q[i].on) { CGPathAddLineToPoint(out, m, q[i].x, q[i].y); continue; } double ex, ey; if (i + 1 >= k) { ex = sx; ey = sy; } else if (q[i + 1].on) { ex = q[i + 1].x; ey = q[i + 1].y; } else { ex = (q[i].x + q[i + 1].x) / 2.0; ey = (q[i].y + q[i + 1].y) / 2.0; } CGPathAddQuadCurveToPoint(out, m, q[i].x, q[i].y, ex, ey); if (i + 1 < k && q[i + 1].on) i++; } CGPathCloseSubpath(out);
  }
  free(p);
}
CGPathRef _MXEFontPath(CGFontRef f, CGGlyph g) {
  if (!f || g >= f->glyphs) return NULL; pthread_mutex_lock(&f->lock); CGPathRef p = f->paths[g];
  if (!p) { CGMutablePathRef q = CGPathCreateMutable(); if (f->cff.at) { uint32_t len, at = cff_item(f, cff_index(f, f->cff.chars), g, &len); int fd = cff_font(f, g); Type2 t = {f, q}; t.local = fd < f->cff.fonts ? f->cff.local[fd] : 0; if (at) type2(&t, at, len, 0); if (t.open) CGPathCloseSubpath(q); } else { int budget = 256; glyf(f, g, &CGAffineTransformIdentity, q, 0, &budget); } p = f->paths[g] = q; }
  pthread_mutex_unlock(&f->lock); return p;
}

// ---- The file

CGFontRef _MXEFontCreate(CFDataRef d, int index) {
  if (!d || CFDataGetLength(d) < 12 || index < 0) return NULL; CGFontRef f = CG_NEW(CGFont); pthread_mutex_init(&f->lock, NULL); f->data = CFDataCreateCopy(NULL, d); f->p = CFDataGetBytePtr(f->data); f->size = (size_t)CFDataGetLength(f->data);
  if (u32(f, 0) == TAG("ttcf")) { if ((uint32_t)index >= u32(f, 8)) { CFRelease(f); return NULL; } f->tables = u32(f, 12 + 4 * (size_t)index); } else if (index) { CFRelease(f); return NULL; }
  uint32_t v = u32(f, f->tables), head = table(f, "head", NULL), hhea = table(f, "hhea", NULL), maxp = table(f, "maxp", NULL), os2 = table(f, "OS/2", NULL), cmap = table(f, "cmap", NULL); f->hmtx = table(f, "hmtx", &f->hmtx_size); f->glyf = table(f, "glyf", &f->glyf_size); f->loca = table(f, "loca", &f->loca_size); cff_open(f);
  if (!(v == 0x10000 || v == TAG("OTTO") || v == TAG("true")) || !head || !maxp) { CFRelease(f); return NULL; }
  f->units = (int)u16(f, head + 18); if (f->units < 16 || f->units > 16384) f->units = 1000; f->long_loca = s16(f, head + 50); f->glyphs = (int)u16(f, maxp + 4); f->metrics = hhea ? (int)u16(f, hhea + 34) : 0; f->paths = calloc((size_t)f->glyphs + 1, sizeof *f->paths);
  f->ascent = s16(f, hhea + 4); f->descent = s16(f, hhea + 6); f->leading = s16(f, hhea + 8); if (!hhea || (!f->ascent && !f->descent)) { f->ascent = os2 ? s16(f, os2 + 68) : f->units * 4 / 5; f->descent = os2 ? s16(f, os2 + 70) : -f->units / 5; f->leading = 0; }
  if (os2 && u16(f, os2) >= 2) { f->x_height = s16(f, os2 + 86); f->cap = s16(f, os2 + 88); }
  // The best table of characters: all of Unicode, its first part, or symbols.
  int best = -1; uint32_t n = cmap ? u16(f, cmap + 2) : 0; for (uint32_t i = 0; i < n; i++) { uint32_t r = cmap + 4 + 8 * i, plat = u16(f, r), enc = u16(f, r + 2); int score = (plat == 3 && enc == 10) || (plat == 0 && (enc == 4 || enc == 6)) ? 4 : (plat == 3 && enc == 1) || (plat == 0 && enc != 5) ? 3 : plat == 3 && enc == 0 ? 2 : plat == 1 ? 1 : 0; uint32_t kind = u16(f, (size_t)cmap + u32(f, r + 4)); if ((kind == 0 || kind == 4 || kind == 6 || kind == 12) && score > best) { best = score; f->cmap = cmap + u32(f, r + 4); } }
#define TOP(c) ({ CGRect r_ = CGPathGetPathBoundingBox(_MXEFontPath(f, _MXEFontGlyph(f, c))); CGRectIsNull(r_) ? f->ascent * 7 / 10 : (int)CGRectGetMaxY(r_); })
  if (!f->cap) f->cap = TOP('H'); if (!f->x_height) f->x_height = TOP('x'); return f;
}
CGGlyph _MXEFontGlyph(CGFontRef f, uint32_t c) {
  size_t t = f->cmap; if (!t) return 0; switch (u16(f, t)) {
    case 0: return c < 256 ? (CGGlyph)u8(f, t + 6 + c) : 0; case 6: { uint32_t first = u16(f, t + 6); return c >= first && c - first < u16(f, t + 8) ? (CGGlyph)u16(f, t + 10 + 2 * (size_t)(c - first)) : 0; }
    case 12: { uint32_t lo = 0, hi = u32(f, t + 12); while (lo < hi) { uint32_t m = lo + (hi - lo) / 2; size_t r = t + 16 + 12 * (size_t)m; if (r + 12 > f->size || c < u32(f, r)) hi = m; else if (c > u32(f, r + 4)) lo = m + 1; else return (CGGlyph)(u32(f, r + 8) + c - u32(f, r)); } return 0; }
    case 4: { if (c > 0xFFFF) return 0; uint32_t n = u16(f, t + 6) / 2, lo = 0, hi = n; while (lo < hi) { uint32_t m = (lo + hi) / 2; if (u16(f, t + 14 + 2 * m) < c) lo = m + 1; else hi = m; } if (lo >= n) return 0; size_t s = t + 16 + 2 * n + 2 * lo, ro = s + 4 * (size_t)n; uint32_t start = u16(f, s), delta = u16(f, s + 2 * (size_t)n), off = u16(f, ro); if (c < start) return 0; if (!off) return (CGGlyph)(c + delta); uint32_t g = u16(f, ro + off + 2 * (size_t)(c - start)); return g ? (CGGlyph)(g + delta) : 0; }
    default: return 0;
  }
}
int _MXEFontAdvance(CGFontRef f, CGGlyph g) { if (!f->metrics || g >= f->glyphs) return 0; size_t k = 4 * (size_t)MIN2((int)g, f->metrics - 1); return k + 2 <= f->hmtx_size ? (int)u16(f, f->hmtx + k) : 0; }
CFStringRef _MXEFontCopyName(CGFontRef f, int id) {
  uint32_t t = table(f, "name", NULL), n = t ? u16(f, t + 2) : 0, best = 0; int rank = 0; for (uint32_t i = 0; i < n; i++) { uint32_t r = t + 6 + 12 * i, plat = u16(f, r), lang = u16(f, r + 4); if (u16(f, r + 6) != (uint32_t)id) continue; int k = plat == 3 && lang == 0x409 ? 4 : plat == 0 ? 3 : plat == 1 && !lang ? 2 : 1; if (k > rank) { rank = k; best = r; } }
  if (!rank) return NULL; size_t at = (size_t)t + u16(f, t + 4) + u16(f, best + 10), len = u16(f, best + 8); if (at + len > f->size) return NULL; return CFStringCreateWithBytes(NULL, f->p + at, (CFIndex)len, u16(f, best) == 1 ? kCFStringEncodingMacRoman : kCFStringEncodingUTF16BE, false);
}
CGFontRef CGFontCreateWithDataProvider(CGDataProviderRef p) { CFDataRef d = CGDataProviderCopyData(p); if (!d) return NULL; CGFontRef f = _MXEFontCreate(d, 0); CFRelease(d); return f; }
CGFontRef (*_MXEFontNamed)(CFStringRef);
CGFontRef CGFontCreateWithFontName(CFStringRef n) { return n && _MXEFontNamed ? _MXEFontNamed(n) : NULL; }
CGFontRef CGFontCreateCopyWithVariations(CGFontRef f, CFDictionaryRef v) { return CGFontRetain(f); }
CFArrayRef CGFontCopyVariationAxes(CGFontRef f) { return NULL; }
CFDictionaryRef CGFontCopyVariations(CGFontRef f) { return NULL; }
size_t CGFontGetNumberOfGlyphs(CGFontRef f) { return f ? (size_t)f->glyphs : 0; }
int CGFontGetUnitsPerEm(CGFontRef f) { return f ? f->units : 0; }
int CGFontGetAscent(CGFontRef f) { return f ? f->ascent : 0; }
int CGFontGetDescent(CGFontRef f) { return f ? f->descent : 0; }
int CGFontGetLeading(CGFontRef f) { return f ? f->leading : 0; }
int CGFontGetCapHeight(CGFontRef f) { return f ? f->cap : 0; }
int CGFontGetXHeight(CGFontRef f) { return f ? f->x_height : 0; }
CFStringRef CGFontCopyPostScriptName(CGFontRef f) { return f ? _MXEFontCopyName(f, 6) : NULL; }
CFStringRef CGFontCopyFullName(CGFontRef f) { return f ? _MXEFontCopyName(f, 4) : NULL; }
CGRect CGFontGetFontBBox(CGFontRef f) { uint32_t h = f ? table(f, "head", NULL) : 0; return h ? CGRectMake(s16(f, h + 36), s16(f, h + 38), s16(f, h + 40) - s16(f, h + 36), s16(f, h + 42) - s16(f, h + 38)) : CGRectZero; }
CGFloat CGFontGetItalicAngle(CGFontRef f) { uint32_t p = f ? table(f, "post", NULL) : 0; return p ? (int32_t)u32(f, p + 4) / 65536.0 : 0; }
CGFloat CGFontGetStemV(CGFontRef f) { return 0; }
bool CGFontGetGlyphAdvances(CGFontRef f, const CGGlyph *g, size_t n, int *out) { if (!f) return false; for (size_t i = 0; i < n; i++) out[i] = _MXEFontAdvance(f, g[i]); return true; }
bool CGFontGetGlyphBBoxes(CGFontRef f, const CGGlyph *g, size_t n, CGRect *out) { if (!f) return false; for (size_t i = 0; i < n; i++) { out[i] = CGPathGetPathBoundingBox(_MXEFontPath(f, g[i])); if (CGRectIsNull(out[i])) out[i] = CGRectZero; } return true; }
CFDataRef CGFontCopyTableForTag(CGFontRef f, uint32_t tag) { size_t n; const uint8_t *p = f ? _MXEFontTable(f, tag, &n) : NULL; return p ? CFDataCreate(NULL, p, (CFIndex)n) : NULL; }
CFArrayRef CGFontCopyTableTags(CGFontRef f) { if (!f) return NULL; CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, NULL); uint32_t n = u16(f, f->tables + 4); for (uint32_t i = 0; i < n; i++) CFArrayAppendValue(a, (void *)(uintptr_t)u32(f, f->tables + 12 + 16 * i)); return a; }
// Names of glyphs in table `post`; the first 258 are the same for all fonts and
// only those that look like the character itself are known here.
CFStringRef CGFontCopyGlyphNameForGlyph(CGFontRef f, CGGlyph g) {
  if (!f || g >= f->glyphs) return NULL; uint32_t size, p = table(f, "post", &size); if (!g) return CFSTR(".notdef"); if (!p || u32(f, p) != 0x20000 || g >= u16(f, p + 32)) return NULL; uint32_t k = u16(f, p + 34 + 2 * (uint32_t)g);
  if (k < 258) { char c = k >= 36 && k <= 61 ? (char)('A' + k - 36) : k >= 68 && k <= 93 ? (char)('a' + k - 68) : 0; return c ? CFStringCreateWithBytes(NULL, (UInt8 *)&c, 1, kCFStringEncodingASCII, false) : k == 3 ? CFSTR("space") : NULL; }
  uint32_t at = p + 34 + 2 * u16(f, p + 32), end = p + size; for (k -= 258; k && at < end; k--) at += u8(f, at) + 1; if (at >= end || at + 1 + u8(f, at) > f->size) return NULL; return CFStringCreateWithBytes(NULL, f->p + at + 1, (CFIndex)u8(f, at), kCFStringEncodingMacRoman, false);
}
// The second half of a pair has no glyph of its own.
void CGFontGetGlyphsForUnichars(CGFontRef f, const UniChar *c, CGGlyph *g, size_t n) {
  for (size_t i = 0; i < n; i++) {
    uint32_t v = c[i];
    const bool pair = v >= 0xD800 && v < 0xDC00 && i + 1 < n && c[i + 1] >= 0xDC00 && c[i + 1] < 0xE000;
    if (pair) v = 0x10000 + ((v - 0xD800) << 10) + (c[i + 1] - 0xDC00u);
    g[i] = f ? _MXEFontGlyph(f, v) : 0;
    if (pair) g[++i] = 0;
  }
}
CGGlyph CGFontGetGlyphWithGlyphName(CGFontRef f, CFStringRef n) { if (!f || !n) return 0; for (int g = 1; g < f->glyphs; g++) { CFStringRef s = CGFontCopyGlyphNameForGlyph(f, (CGGlyph)g); bool same = s && CFEqual(s, n); if (s) CFRelease(s); if (same) return (CGGlyph)g; } return 0; }
CGFontRef CGFontCreateWithPlatformFont(void *p) { return NULL; }
const CFStringRef kCGFontVariationAxisName = CFSTR("kCGFontVariationAxisName"), kCGFontVariationAxisMinValue = CFSTR("kCGFontVariationAxisMinValue"),
    kCGFontVariationAxisMaxValue = CFSTR("kCGFontVariationAxisMaxValue"), kCGFontVariationAxisDefaultValue = CFSTR("kCGFontVariationAxisDefaultValue");
