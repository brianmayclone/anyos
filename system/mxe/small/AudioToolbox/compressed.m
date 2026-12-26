#include "compressed.h"
#include "../../codec/aac.h"

enum { BAD_STATE = '!stt', BAD_DATA = 'bada', FRAMES = MXE_AAC_FRAMES, MOST_PACKET = 768 }; // bytes of a packet for each channel

struct Coder {
  Converter *plain;            // between the samples of the program and floats, a block for each channel
  MXEAac *codec;
  bool encodes, ended;
  UInt32 bits_per_second, mode, layout, prime[2];
  NSData *config;              // of the sound to decode
  float *block[MOST_CHANNELS]; // samples on the way: `from` up to `count`
  UInt32 from, count;
  Converter *owner; Source source; void *x; OSStatus error; // of the call that runs
  UInt8 *input; UInt32 left; const PacketPlace *places; UInt32 packets;
};

// ---- The codec comes when a program needs it.
static struct {
  __typeof__(mxe_aac_encoder) *encoder; __typeof__(mxe_aac_delay) *delay; __typeof__(mxe_aac_config) *config; __typeof__(mxe_aac_encode) *encode;
  __typeof__(mxe_aac_decoder) *decoder; __typeof__(mxe_aac_decode) *decode; __typeof__(mxe_aac_samples) *samples; __typeof__(mxe_aac_rate) *rate;
  __typeof__(mxe_aac_reset) *reset; __typeof__(mxe_aac_close) *close;
} aac;
static bool present(void) {
  static dispatch_once_t once; static bool all;
  dispatch_once(&once, ^{
    void *lib = dlopen("/usr/lib/system/libmxe_codec.dylib", RTLD_NOW | RTLD_LOCAL); if (!lib) return; all = true;
#define FIND(n) all = (aac.n = dlsym(lib, "mxe_aac_" #n)) && all
    FIND(encoder); FIND(delay); FIND(config); FIND(encode); FIND(decoder); FIND(decode); FIND(samples); FIND(rate); FIND(reset); FIND(close);
#undef FIND
  });
  return all;
}

// ---- What AAC is
static const UInt32 rates[] = {96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350};
static int rate_index(double rate) { for (int i = 0; i < 13; i++) if (rates[i] == rate) return i; return -1; }
bool compressed(const Format *f) { return f->kind == 'aac ' || f->kind == 'aach' || f->kind == 'aacp'; }

// Bits per second that programs may choose from.
static UInt32 choices(const Format *f, Float64 (*out)[2]) {
  static const UInt32 each[] = {8, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 72, 80, 96, 112, 128, 144, 160, 192, 224, 256, 288};
  UInt32 n = 0; double most = fmin(6 * f->rate, 288000), least = fmin(f->rate / 2, 24000);
  for (UInt32 i = 0; i < sizeof each / 4; i++) { double r = each[i] * 1000.; if (r < least || r > most) continue; if (out) out[n][0] = out[n][1] = r * f->channels; n++; }
  return n;
}
static UInt32 nearest(const Format *f, UInt32 wanted) {
  Float64 list[32][2]; UInt32 n = choices(f, list), best = 0; for (UInt32 i = 0; i < n; i++) if (!best || fabs(list[i][0] - wanted) < fabs((double)best - wanted)) best = (UInt32)list[i][0]; return best;
}

// Which channel of the program is left, right, centre, bass, back left, back right.
// AAC itself puts the centre first and the bass last.
static void arrange(Converter *c) {
  static const SInt32 own[7][6] = {{0}, {0}, {0, 1}, {1, 2, 0}, {1, 2, 0, 3}, {1, 2, 0, 3, 4}, {1, 2, 0, 5, 3, 4}};
  struct Coder *k = c->coder; UInt32 n = (k->encodes ? c->to : c->from).channels, tag = k->layout; if (n > 6) return;
  bool centre_first = !tag || tag == (114 << 16 | 3) || tag == (116 << 16 | 4) || tag == (120 << 16 | 5) || tag == (124 << 16 | 6);
  if ((k->encodes ? c->from : c->to).channels != n) return;
  for (SInt32 i = 0; i < (SInt32)n; i++) if (!centre_first) k->plain->map[i] = i; else if (k->encodes) k->plain->map[i] = own[n][i]; else k->plain->map[own[n][i]] = i;
}

// The configuration in a cookie: a descriptor of the stream, or itself.
static NSData *config_in(const UInt8 *p, UInt32 n) {
  if (n >= 2 && p[0] != 3) return [NSData dataWithBytes:p length:n];
  for (UInt32 i = 0; i + 2 <= n;) {
    UInt8 tag = p[i++]; UInt32 length = 0; for (int k = 0; k < 4 && i < n; k++) { UInt8 b = p[i++]; length = length << 7 | (b & 127); if (!(b & 128)) break; }
    if (tag == 3) { if (i + 3 > n) return nil; UInt8 flags = p[i + 2]; i += 3; if (flags & 128) i += 2; if (flags & 64) { if (i >= n) return nil; i += 1 + p[i]; } if (flags & 32) i += 2; }
    else if (tag == 4) i += 13; else if (tag == 5) return length >= 2 && length <= n - i ? [NSData dataWithBytes:p + i length:length] : nil; else { if (length > n - i) return nil; i += length; }
  }
  return nil;
}
static UInt32 cookie(struct Coder *k, UInt8 *out) {
  UInt8 config[64]; UInt32 n = (UInt32)aac.config(k->codec, config, sizeof config), at = 0, rate = k->bits_per_second; UInt8 all[128];
#define PUT(...) do { UInt8 v[] = {__VA_ARGS__}; memcpy(all + at, v, sizeof v); at += sizeof v; } while (0)
#define PART(tag, length) PUT(tag, 0x80, 0x80, 0x80, (UInt8)(length))
#define WORD(v) PUT((UInt8)((v) >> 24), (UInt8)((v) >> 16), (UInt8)((v) >> 8), (UInt8)(v))
  PART(3, 3 + 5 + 13 + 5 + n + 5 + 1); PUT(0, 0, 0); PART(4, 13 + 5 + n); PUT(0x40, 0x14, 0, 0x18, 0); WORD(rate); WORD(rate); PART(5, n); memcpy(all + at, config, n); at += n; PART(6, 1); PUT(2);
  if (out) memcpy(out, all, at); return at;
}

// ---- Opening
static OSStatus open_codec(Converter *c) {
  struct Coder *k = c->coder; if (k->codec) return 0;
  if (k->encodes) { k->codec = aac.encoder((int)c->to.rate, (int)c->to.channels, (int)k->bits_per_second); if (k->codec) k->prime[0] = (UInt32)aac.delay(k->codec); }
  else {
    NSData *d = k->config; UInt8 made[2];
    if (!d) { int r = rate_index(c->from.rate); if (r < 0 || c->from.kind != 'aac ') return BAD_STATE; made[0] = (UInt8)(2 << 3 | r >> 1); made[1] = (UInt8)(r << 7 | c->from.channels << 3); d = [NSData dataWithBytes:made length:2]; }
    k->codec = aac.decoder([d bytes], (int)[d length]);
  }
  return k->codec ? 0 : BAD_CONVERSION;
}
static void close_codec(struct Coder *k) { if (k->codec) aac.close(k->codec); k->codec = NULL; }

OSStatus coder_new(Converter *c) {
  bool encodes = compressed(&c->to); Format *coded = encodes ? &c->to : &c->from; const Format *samples = encodes ? &c->from : &c->to;
  if (encodes == compressed(&c->from) || !usable(samples) || !present()) return BAD_CONVERSION;
  if (!coded->rate) coded->rate = samples->rate; if (!coded->channels) coded->channels = samples->channels;
  if (!coded->channels || coded->channels > MXE_AAC_CHANNELS || (encodes && (coded->kind != 'aac ' || rate_index(coded->rate) < 0))) return BAD_CONVERSION;
  if (!coded->packet_frames) coded->packet_frames = coded->kind == 'aac ' ? FRAMES : 2 * FRAMES; coded->packet_bytes = coded->frame_bytes = coded->bits = 0;
  Format inner = floats(coded->rate, coded->channels, true); struct Coder *k = calloc(1, sizeof *k); OSStatus e = AudioConverterNew(encodes ? samples : &inner, encodes ? &inner : samples, &k->plain); if (e) { free(k); return e; }
  k->encodes = encodes; k->owner = c; for (UInt32 i = 0; i < coded->channels; i++) k->block[i] = calloc(encodes ? FRAMES : 4 * FRAMES, 4);
  c->coder = k; if (encodes) k->bits_per_second = nearest(coded, 64000 * coded->channels); arrange(c); return 0;
}
void coder_dispose(Converter *c) { struct Coder *k = c->coder; close_codec(k); AudioConverterDispose(k->plain); for (UInt32 i = 0; i < MOST_CHANNELS; i++) free(k->block[i]); [k->config release]; free(k); c->coder = NULL; }
void coder_reset(Converter *c) { struct Coder *k = c->coder; if (k->encodes) close_codec(k); else if (k->codec) aac.reset(k->codec); AudioConverterReset(k->plain); k->from = k->count = k->left = k->packets = 0; k->ended = false; }

// ---- Properties
OSStatus coder_set(Converter *c, UInt32 what, UInt32 n, const void *v) {
  struct Coder *k = c->coder; UInt32 w = 0; if (n >= 4) memcpy(&w, v, 4);
  switch (what) {
    case 'brat': case 'acbf': if (!k->encodes) return NO_PROPERTY; if (n < 4) return BAD_SIZE; if (what == 'acbf') { k->mode = w; return 0; }
      if (k->count || k->ended) return BAD_STATE; k->bits_per_second = nearest(&c->to, w); close_codec(k); return 0;
    case 'vbrq': if (!k->encodes) return NO_PROPERTY; if (n < 4) return BAD_SIZE; if (k->count || k->ended) return BAD_STATE; // 0 to 127: from small to good
      k->bits_per_second = nearest(&c->to, (24000 + 1300 * MIN(w, 127)) * c->to.channels); close_codec(k); return 0;
    case 'cmgc': case 'dmgc': { if (k->encodes) return NO_PROPERTY; NSData *d = config_in(v, n); if (!d) return BAD_DATA; [k->config release]; k->config = [d retain]; close_codec(k); return 0; }
    case 'icl ': case 'ocl ': if (n < 4) return BAD_SIZE; if (k->encodes == (what == 'icl ')) { k->layout = w; arrange(c); } return 0;
    case 'prim': if (n < 8) return BAD_SIZE; memcpy(k->prime, v, 8); return 0;
    case 'chmp': return AudioConverterSetProperty(k->plain, what, n, v);
    case 'acfd': case 'acod': {
      // The format of the samples may change after all, for example once the program knows the channels of the stream.
      if (n < sizeof(Format)) return BAD_SIZE; Format f; memcpy(&f, v, sizeof f); Format *own = what == 'acfd' ? &c->from : &c->to; if ((what == 'acfd') != k->encodes) return f.kind == own->kind && f.rate == own->rate && f.channels == own->channels ? 0 : BAD_CONVERSION;
      if (!usable(&f)) return BAD_CONVERSION; const Format *coded = k->encodes ? &c->to : &c->from; Format inner = floats(coded->rate, coded->channels, true); Converter *plain; OSStatus e = AudioConverterNew(k->encodes ? &f : &inner, k->encodes ? &inner : &f, &plain); if (e) return e;
      AudioConverterDispose(k->plain); k->plain = plain; *own = f; arrange(c); return 0; }
    case 'cdqu': case 'srcq': case 'srca': case 'prmm': return 0;
  }
  return NO_PROPERTY;
}
OSStatus coder_get(Converter *c, UInt32 what, UInt32 *n, void *v, Boolean *writable) {
  struct Coder *k = c->coder; union { UInt32 word, two[2]; Format f; Float64 list[32][2]; UInt8 bytes[128]; } u; UInt32 size = 4; bool set = false; const Format *samples = k->encodes ? &c->from : &c->to; OSStatus e;
  switch (what) {
    case 'acfd': u.f = c->from; size = sizeof u.f; break; case 'acod': u.f = c->to; size = sizeof u.f; break;
    case 'xops': case 'mops': u.word = k->encodes ? MOST_PACKET * c->to.channels : samples->packet_bytes; break;
    case 'xips': case 'mips': u.word = k->encodes ? samples->packet_bytes : MOST_PACKET * c->from.channels; break;
    case 'cobs': case 'cibs': { // room for as much as the other side holds
      if (v && *n < 4) return BAD_SIZE; if (v) memcpy(&u.word, v, 4); else u.word = 0; bool packets = k->encodes == (what == 'cobs'); double each = c->to.rate / c->from.rate, frames = k->encodes ? FRAMES : c->from.packet_frames; UInt32 most = MOST_PACKET * (k->encodes ? c->to : c->from).channels;
      if (k->encodes) each = 1 / each; // samples of the program for one of the codec
      u.word = packets ? (UInt32)ceil(u.word / samples->frame_bytes / (each * frames)) * most : (UInt32)ceil(u.word / most * each * frames) * samples->frame_bytes; break; }
    case 'brat': if (!k->encodes) return NO_PROPERTY; u.word = k->bits_per_second; set = true; break; case 'acbf': if (!k->encodes) return NO_PROPERTY; u.word = k->mode; set = true; break;
    case 'aebr': case 'vebr': if (!k->encodes) return NO_PROPERTY; size = 16 * choices(&c->to, u.list); break;
    case 'prim': if (k->encodes && (e = open_codec(c))) return e; memcpy(u.two, k->prime, size = 8); set = true; break;
    case 'cmgc': if (!k->encodes) return NO_PROPERTY; if ((e = open_codec(c))) return e; size = cookie(k, u.bytes); break;
    default: return NO_PROPERTY;
  }
  if (writable) *writable = set; if (!v) { if (n) *n = size; return 0; } if (*n < size) return BAD_SIZE; memcpy(v, &u, *n = size); return 0;
}

// ---- Encoding
static OSStatus ask(void *plain, UInt32 *n, Buffers *b, void **d, void *x) { struct Coder *k = x; return k->source(k->owner, n, b, d, k->x); }
static UInt32 empty_block(const struct Coder *k, UInt32 channels, UInt32 room, Buffers *b) { b->count = channels; for (UInt32 i = 0; i < channels; i++) b->buffers[i] = (Buffer){1, (room - k->count) * 4, k->block[i] + k->count}; return room - k->count; }
static OSStatus encode(Converter *c, UInt32 *n, Buffers *b, PacketPlace *places) {
  struct Coder *k = c->coder; UInt32 want = *n, made = 0, used = 0, room = b->count ? b->buffers[0].bytes : 0, channels = c->to.channels; UInt8 *out = b->count ? b->buffers[0].data : NULL; OSStatus e = 0; if (!out) return -50;
  Buffers *in = calloc(1, sizeof(Buffers) + channels * sizeof(Buffer));
  while (made < want && room - used >= MOST_PACKET * channels) {
    if (!k->ended) {
      UInt32 got = empty_block(k, channels, FRAMES, in); e = AudioConverterFillComplexBuffer(k->plain, ask, k, &got, in, NULL); k->count += got;
      if (k->count < FRAMES) { if (e) break; k->ended = true; } // no more now, or never
    }
    int size = aac.encode(k->codec, k->count ? k->block : NULL, (int)k->count, out + used, (int)(room - used)); bool last = !k->count; k->count = 0; if (size < 0) { e = BAD_DATA; break; }
    if (!size) { if (last) break; continue; }
    if (places) places[made] = (PacketPlace){used, 0, (UInt32)size}; used += (UInt32)size; made++;
  }
  free(in); if (!made && want && !e && !k->ended) e = BAD_SIZE; *n = made; b->buffers[0].bytes = used; b->buffers[0].channels = channels; return e;
}

// ---- Decoding
// Puts the samples of the next packet into the block. False without one.
static bool next_packet(struct Coder *k) {
  if (!k->packets) {
    UInt32 n = 1; Buffers b = {1, {{k->owner->from.channels, 0, NULL}}}; void *places = NULL; k->error = k->source(k->owner, &n, &b, &places, k->x); if (!n || !b.count || !b.buffers[0].data) return false;
    k->input = b.buffers[0].data; k->left = b.buffers[0].bytes; k->places = places; k->packets = places ? n : 1;
  }
  const UInt8 *p = k->input; UInt32 size = k->left; if (k->places) { const PacketPlace *q = k->places++; if (q->start < 0 || q->start > k->left || q->bytes > k->left - q->start) { k->packets = 0; k->error = BAD_DATA; return false; } p += q->start; size = q->bytes; }
  k->packets--; int got = aac.decode(k->codec, p, (int)size); if (got < 0 || got > 4 * FRAMES) { k->error = BAD_DATA; return false; }
  for (UInt32 i = 0; i < k->owner->from.channels; i++) { const float *s = aac.samples(k->codec, (int)i); if (s) memcpy(k->block[i], s, (size_t)got * 4); else memset(k->block[i], 0, (size_t)got * 4); }
  k->from = 0; k->count = (UInt32)got; return true;
}
static OSStatus decoded(void *plain, UInt32 *n, Buffers *b, void **d, void *x) {
  struct Coder *k = x; while (k->from >= k->count) if (!next_packet(k)) { *n = 0; return k->error; }
  *n = MIN(*n, k->count - k->from); for (UInt32 i = 0; i < b->count; i++) b->buffers[i] = (Buffer){1, *n * 4, k->block[i] + k->from}; k->from += *n; return 0;
}

OSStatus coder_fill(Converter *c, Source f, void *x, UInt32 *n, Buffers *b, PacketPlace *places) {
  struct Coder *k = c->coder; OSStatus e = open_codec(c); if (e) { *n = 0; return e; } k->source = f; k->x = x; k->error = 0;
  return k->encodes ? encode(c, n, b, places) : AudioConverterFillComplexBuffer(k->plain, decoded, k, n, b, NULL);
}
