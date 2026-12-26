// Changing between formats of plain samples. compressed.m has AAC.
#include "compressed.h"

// With MXE_DEBUG: what a program wanted that a converter does not do.
static OSStatus told(const char *what, UInt32 p, OSStatus e) {
  static int debug = -1; if (debug < 0) debug = getenv("MXE_DEBUG") != NULL;
  if (e && debug) fprintf(stderr, "MXE: a sound converter cannot %s '%c%c%c%c': %d\n", what, (char)(p >> 24), (char)(p >> 16), (char)(p >> 8), (char)p, (int)e); return e;
}
static void shown(const char *what, const Format *f) { fprintf(stderr, "MXE: a sound converter %s '%c%c%c%c' %g Hz, %u channels, %u bits, flags %x, %u bytes for %u frames\n", what, (char)(f->kind >> 24), (char)(f->kind >> 16), (char)(f->kind >> 8), (char)f->kind, f->rate, (unsigned)f->channels, (unsigned)f->bits, (unsigned)f->flags, (unsigned)f->packet_bytes, (unsigned)f->packet_frames); }

static void renew(Converter *c) { c->have = 1; c->at = 1; for (UInt32 k = 0; k < MOST_CHANNELS; k++) if (c->held[k]) c->held[k][0] = 0; }
static OSStatus converter_new(const Format *a, const Format *b, Converter **out) {
  if (!a || !b || !out) return -50; *out = NULL;
  if (compressed(a) || compressed(b)) { Converter *c = calloc(1, sizeof *c); c->magic = 'conv'; c->from = *a; c->to = *b; OSStatus e = coder_new(c); if (e) free(c); else *out = c; return e; }
  if (!usable(a) || !usable(b)) return BAD_CONVERSION; Converter *c = calloc(1, sizeof *c); c->magic = 'conv'; c->from = *a; c->to = *b; c->room = 2 * SLICE; for (UInt32 k = 0; k < a->channels; k++) c->held[k] = calloc(c->room, 4);
  for (UInt32 k = 0; k < MOST_CHANNELS; k++) c->map[k] = a->channels == 1 ? 0 : k < a->channels ? (SInt32)k : -1; renew(c); *out = c; return 0;
}
OSStatus AudioConverterDispose(Converter *c) { if (!c || c->magic != 'conv') return -50; if (c->coder) coder_dispose(c); for (UInt32 k = 0; k < MOST_CHANNELS; k++) free(c->held[k]); c->magic = 0; free(c); return 0; } 
OSStatus AudioConverterReset(Converter *c) { if (!c || c->magic != 'conv') return -50; if (c->coder) { coder_reset(c); return 0; } renew(c); return 0; }
static OSStatus converter_set(Converter *c, UInt32 p, UInt32 n, const void *v) { if (!c || !v) return -50; if (c->coder) return coder_set(c, p, n, v); switch (p) { case 'chmp': if (n > sizeof c->map) return BAD_SIZE; memcpy(c->map, v, n); return 0; case 'srcq': case 'srca': case 'prmm': case 'cdqu': return 0; } return NO_PROPERTY; }
static OSStatus converter_get(Converter *c, UInt32 p, UInt32 *n, void *v) { if (!c || !n || !v) return -50; if (c->coder) return coder_get(c, p, n, v, NULL); UInt32 w; switch (p) { case 'acfd': case 'acod': if (*n < sizeof(Format)) return BAD_SIZE; memcpy(v, p == 'acfd' ? &c->from : &c->to, *n = sizeof(Format)); return 0; case 'xops': case 'mops': w = c->to.packet_bytes; break; case 'mips': case 'xips': w = c->from.packet_bytes; break;
    case 'cobs': if (*n < 4) return BAD_SIZE; memcpy(&w, v, 4); w = (UInt32)(w / c->from.frame_bytes * c->to.rate / c->from.rate) * c->to.frame_bytes; break; case 'cibs': if (*n < 4) return BAD_SIZE; memcpy(&w, v, 4); w = (UInt32)ceil(w / c->to.frame_bytes * c->from.rate / c->to.rate) * c->from.frame_bytes; break; default: return NO_PROPERTY; } if (*n < 4) return BAD_SIZE; memcpy(v, &w, *n = 4); return 0; }
OSStatus AudioConverterGetPropertyInfo(Converter *c, UInt32 p, UInt32 *n, Boolean *writable) {
  if (!c || c->magic != 'conv') return -50; if (c->coder) return coder_get(c, p, n, NULL, writable); UInt32 size;
  switch (p) { case 'acfd': case 'acod': size = sizeof(Format); break; case 'xops': case 'mops': case 'mips': case 'xips': case 'cobs': case 'cibs': size = 4; break; default: return NO_PROPERTY; } if (n) *n = size; if (writable) *writable = false; return 0;
}
static void take(Converter *c, const Buffers *b, UInt32 from, UInt32 n) { for (UInt32 k = 0; k < c->from.channels; k++) load(&c->from, b, k, from, n, c->held[k] + c->have); c->have += n; }
// Makes up to `n` frames of what is held, and forgets what is no longer needed.
static UInt32 give(Converter *c, Buffers *b, UInt32 done, UInt32 n) {
  double step = c->from.rate / c->to.rate; UInt32 made = 0; float line[256];
  while (made < n && c->at <= c->have - 1) { UInt32 m = 0; double at = c->at; while (m < 256 && made + m < n && at <= c->have - 1) { m++; at += step; }
    for (UInt32 k = 0; k < c->to.channels; k++) { SInt32 s = c->map[k]; at = c->at; for (UInt32 i = 0; i < m; i++, at += step) { if (s < 0 || (UInt32)s >= c->from.channels) { line[i] = 0; continue; } UInt32 j = (UInt32)at; float t = (float)(at - j), a = c->held[s][j]; line[i] = t ? a + (c->held[s][j + 1] - a) * t : a; } store(&c->to, b, k, done + made, m, line); } c->at = at; made += m; }
  UInt32 gone = (UInt32)fmin(c->at, c->have - 1); if (gone) { for (UInt32 k = 0; k < c->from.channels; k++) memmove(c->held[k], c->held[k] + gone, (c->have - gone) * 4); c->have -= gone; c->at -= gone; } return made;
}
static UInt32 holds(const Format *f, const Buffers *b) { return b->count ? b->buffers[0].bytes / f->frame_bytes : 0; }
static void filled(const Format *f, Buffers *b, UInt32 n) { for (UInt32 i = 0; i < b->count; i++) b->buffers[i].bytes = n * f->frame_bytes; }
OSStatus AudioConverterFillComplexBuffer(Converter *c, Source f, void *x, UInt32 *n, Buffers *b, void *d) {
  if (!c || c->magic != 'conv' || !f || !n || !b) return -50; if (c->coder) return coder_fill(c, f, x, n, b, d); UInt32 want = MIN(*n, holds(&c->to, b)), done = 0; OSStatus e = 0; UInt32 count = c->from.flags & SEPARATE ? c->from.channels : 1; Buffers *in = calloc(1, sizeof(Buffers) + count * sizeof(Buffer));
  while ((done += give(c, b, done, want - done)) < want) {
    UInt32 need = (UInt32)fmin(ceil((want - done) * c->from.rate / c->to.rate) + 1, c->room - c->have); if (c->from.rate == c->to.rate) need = MIN(want - done, c->room - c->have); in->count = count; for (UInt32 i = 0; i < count; i++) in->buffers[i] = (Buffer){c->from.flags & SEPARATE ? 1 : c->from.channels, need * c->from.frame_bytes, NULL};
    UInt32 got = need; e = f(c, &got, in, NULL, x); got = MIN(got, holds(&c->from, in)); if (!got) break; for (UInt32 k = 0; k < got;) { UInt32 m = MIN(got - k, c->room - c->have); if (!m) { done += give(c, b, done, want - done); m = MIN(got - k, c->room - c->have); if (!m) break; } take(c, in, k, m); k += m; } if (e) { done += give(c, b, done, want - done); break; } }
  free(in); *n = done; filled(&c->to, b, done); return e;
}
OSStatus AudioConverterConvertComplexBuffer(Converter *c, UInt32 n, const Buffers *in, Buffers *out) { if (!c || c->magic != 'conv' || !in || !out) return -50; if (c->coder || c->from.rate != c->to.rate) return 'op??'; if (holds(&c->from, in) < n || holds(&c->to, out) < n) return BAD_SIZE; for (UInt32 k = 0; k < n;) { UInt32 m = MIN(n - k, SLICE); take(c, in, k, m); give(c, out, k, m); k += m; } filled(&c->to, out, n); return 0; }
OSStatus AudioConverterConvertBuffer(Converter *c, UInt32 n, const void *in, UInt32 *m, void *out) { if (!c || c->magic != 'conv' || !m) return -50; if (c->coder || (c->from.flags | c->to.flags) & SEPARATE && (c->from.channels > 1 || c->to.channels > 1)) return 'op??'; Buffers a = {1, {{c->from.channels, n, (void *)in}}}, b = {1, {{c->to.channels, *m, out}}}; OSStatus e = AudioConverterConvertComplexBuffer(c, n / c->from.frame_bytes, &a, &b); *m = e ? 0 : b.buffers[0].bytes; return e; }
OSStatus AudioConverterNew(const Format *a, const Format *b, Converter **out) { OSStatus e = converter_new(a, b, out); if (getenv("MXE_DEBUG") && a && b) { shown(e ? "cannot be made from" : "from", a); shown("to", b); } return e; }
OSStatus AudioConverterSetProperty(Converter *c, UInt32 p, UInt32 n, const void *v) { return told("set", p, converter_set(c, p, n, v)); }
OSStatus AudioConverterGetProperty(Converter *c, UInt32 p, UInt32 *n, void *v) { return told("tell", p, converter_get(c, p, n, v)); }
