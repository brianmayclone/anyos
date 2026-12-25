// Reads the size of a picture from the parameters at the start of H.264 and HEVC.
#include "samples.h"
typedef struct { const uint8_t *data; size_t length, at; int zeros; bool bad; } Bits; // `at` counts bits
static uint32_t one(Bits *b) {
  size_t i = b->at / 8; if (i >= b->length) { b->bad = true; return 0; }
  // A 3 behind two zeros only keeps the start of a unit from appearing in the data.
  if (!(b->at & 7) && i >= 2 && b->data[i] == 3 && !b->data[i - 1] && !b->data[i - 2]) { b->at += 8; if (++i >= b->length) { b->bad = true; return 0; } }
  uint32_t v = b->data[i] >> (7 - (b->at & 7)) & 1; b->at++; return v;
}
static uint32_t bits(Bits *b, int n) { uint32_t v = 0; while (n--) v = v << 1 | one(b); return v; }
static uint32_t code(Bits *b) { int n = 0; while (!one(b) && !b->bad) if (++n > 31) { b->bad = true; return 0; } return (1u << n) - 1 + bits(b, n); }
static int32_t signed_code(Bits *b) { uint32_t v = code(b); return v & 1 ? (int32_t)(v / 2 + 1) : -(int32_t)(v / 2); }
static void scaling(Bits *b, int n) { int last = 8, next = 8; for (int i = 0; i < n && !b->bad; i++) { if (next) next = (last + signed_code(b) + 256) % 256; if (next) last = next; } }

static bool h264(Bits *b, int32_t *w, int32_t *h) {
  uint32_t profile = bits(b, 8), chroma = 1, apart = 0; bits(b, 16); code(b);
  static const uint8_t high[] = {100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135};
  if (memchr(high, (int)profile, sizeof high)) { chroma = code(b); if (chroma == 3) apart = one(b); code(b); code(b); one(b); if (one(b)) for (int i = 0; i < (chroma == 3 ? 12 : 8); i++) if (one(b)) scaling(b, i < 6 ? 16 : 64); }
  code(b); uint32_t order = code(b); if (order == 0) code(b); else if (order == 1) { one(b); signed_code(b); signed_code(b); uint32_t n = code(b); if (n > 255) return false; while (n--) signed_code(b); }
  code(b); one(b); uint32_t across = code(b) + 1, down = code(b) + 1, frames = one(b); if (!frames) one(b); one(b); uint32_t cut[4] = {0}; if (one(b)) for (int i = 0; i < 4; i++) cut[i] = code(b);
  if (b->bad || across > 1024 || down > 1024) return false; if (apart) chroma = 0; uint32_t x = chroma == 1 || chroma == 2 ? 2 : 1, y = (chroma == 1 ? 2 : 1) * (2 - frames);
  *w = (int32_t)(across * 16 - x * (cut[0] + cut[1])); *h = (int32_t)(down * 16 * (2 - frames) - y * (cut[2] + cut[3])); return *w > 0 && *h > 0;
}
static bool hevc(Bits *b, int32_t *w, int32_t *h) {
  bits(b, 4); uint32_t layers = bits(b, 3), profile[8] = {0}, level[8] = {0}; one(b); bits(b, 32); bits(b, 32); bits(b, 24); bits(b, 8); // general profile, 88 bits, and level
  for (uint32_t i = 0; i < layers; i++) { profile[i] = one(b); level[i] = one(b); } if (layers) for (uint32_t i = layers; i < 8; i++) bits(b, 2);
  for (uint32_t i = 0; i < layers; i++) { if (profile[i]) { bits(b, 32); bits(b, 32); bits(b, 24); } if (level[i]) bits(b, 8); }
  code(b); uint32_t chroma = code(b); if (chroma == 3 && one(b)) chroma = 0; uint32_t across = code(b), down = code(b), cut[4] = {0}; if (one(b)) for (int i = 0; i < 4; i++) cut[i] = code(b);
  if (b->bad || !across || !down || across > 16384 || down > 16384) return false; uint32_t x = chroma == 1 || chroma == 2 ? 2 : 1, y = chroma == 1 ? 2 : 1;
  *w = (int32_t)(across - x * (cut[0] + cut[1])); *h = (int32_t)(down - y * (cut[2] + cut[3])); return *w > 0 && *h > 0;
}
bool MXEMediaSize(const uint8_t *set, size_t n, bool is_hevc, int32_t *w, int32_t *h) {
  Bits b = {set, n, is_hevc ? 16 : 8, 0, false}; return n > 4 && (is_hevc ? hevc(&b, w, h) : h264(&b, w, h));
}
