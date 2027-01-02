// Sound, shared by CoreAudio, AudioUnit and AudioToolbox. The desktop takes and
// gives 48 kHz, two channels, 16 bits. It mixes the programs.
#pragma once
#import <Foundation/Foundation.h>
#include <Block.h>
#include <dlfcn.h>
#include <mach/mach_time.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
#pragma clang diagnostic ignored "-Wunused-function"

typedef struct { Float64 rate; UInt32 kind, flags, packet_bytes, packet_frames, frame_bytes, channels, bits, reserved; } Format;
typedef struct { UInt32 channels, bytes; void *data; } Buffer;
typedef struct { UInt32 count; Buffer buffers[1]; } Buffers;
typedef struct { Float64 sample; UInt64 host; Float64 scalar; UInt64 word; UInt8 smpte[24]; UInt32 flags, reserved; } Stamp;
enum { FLOATS = 1, BIG = 2, SIGNED = 4, PACKED = 8, SEPARATE = 32, RATE = 48000, MOST_CHANNELS = 8, SLICE = 4096, QUEUE = 4608 };

/// 0: rate of the output, or an error. 1: takes frames, returns how many. 2: frames still to be heard.
/// 3: whether somebody can hear it. Without a sound card the sound goes nowhere, at its real speed.
enum { SOUND_DENIED = -2 };
extern int mxe_sound(int what, const void *frames, unsigned long count);

static bool usable(const Format *f) {
  if (f->kind != 'lpcm' || !f->channels || f->channels > MOST_CHANNELS || !(f->rate >= 1000 && f->rate <= 768000) || f->packet_frames != 1) return false;
  UInt32 wide = f->frame_bytes / (f->flags & SEPARATE ? 1 : f->channels); if (wide * (f->flags & SEPARATE ? 1 : f->channels) != f->frame_bytes || f->bits > wide * 8) return false;
  return f->flags & FLOATS ? (f->bits == 32 && wide == 4) || (f->bits == 64 && wide == 8) : f->bits >= 8 && f->bits <= 32 && f->bits % 8 == 0 && wide <= 4;
}
static Format floats(double rate, UInt32 channels, bool separate) { UInt32 n = separate ? 4 : 4 * channels; return (Format){rate, 'lpcm', FLOATS | PACKED | (separate ? SEPARATE : 0), n, 1, n, channels, 32, 0}; }

// One channel between any format and floats.
static UInt8 *place(const Format *f, const Buffers *b, UInt32 channel, UInt32 *step, UInt32 *room) {
  UInt32 wide = f->flags & SEPARATE ? f->frame_bytes : f->frame_bytes / f->channels, i = f->flags & SEPARATE ? channel : 0; if (i >= b->count || !b->buffers[i].data) return NULL;
  *step = f->frame_bytes; *room = b->buffers[i].bytes / f->frame_bytes; return (UInt8 *)b->buffers[i].data + (f->flags & SEPARATE ? 0 : channel * wide);
}
static void load(const Format *f, const Buffers *b, UInt32 channel, UInt32 from, UInt32 n, float *out) {
  UInt32 step, room; UInt8 *p = place(f, b, channel, &step, &room); if (!p) { memset(out, 0, n * 4); return; }
  UInt32 wide = f->flags & SEPARATE ? f->frame_bytes : f->frame_bytes / f->channels, used = f->bits / 8; bool high = !(f->flags & PACKED) && f->flags & 16, big = f->flags & BIG;
  for (UInt32 i = 0; i < n; i++) {
    if (from + i >= room) { out[i] = 0; continue; } const UInt8 *q = p + (size_t)(from + i) * step; UInt64 v = 0; for (UInt32 k = 0; k < wide; k++) v |= (UInt64)q[big ? wide - 1 - k : k] << 8 * k;
    if (f->flags & FLOATS) { if (wide == 4) { UInt32 w = (UInt32)v; memcpy(&out[i], &w, 4); } else { double d; memcpy(&d, &v, 8); out[i] = (float)d; } continue; }
    if (high) v >>= 8 * (wide - used); SInt32 s = (SInt32)((UInt32)v << (32 - f->bits)); if (!(f->flags & SIGNED)) s ^= INT32_MIN; out[i] = s / 2147483648.f;
  }
}
static void store(const Format *f, const Buffers *b, UInt32 channel, UInt32 from, UInt32 n, const float *in) {
  UInt32 step, room; UInt8 *p = place(f, b, channel, &step, &room); if (!p) return;
  UInt32 wide = f->flags & SEPARATE ? f->frame_bytes : f->frame_bytes / f->channels, used = f->bits / 8; bool high = !(f->flags & PACKED) && f->flags & 16, big = f->flags & BIG;
  for (UInt32 i = 0; i < n && from + i < room; i++) {
    UInt8 *q = p + (size_t)(from + i) * step; UInt64 v = 0;
    if (f->flags & FLOATS) { if (wide == 4) { UInt32 w; memcpy(&w, &in[i], 4); v = w; } else { double d = in[i]; memcpy(&v, &d, 8); } }
    else { double most = ldexp(1, (int)f->bits - 1), x = isfinite(in[i]) ? in[i] * most : 0; SInt64 s = (SInt64)rint(fmin(fmax(x, -most), most - 1)); if (!(f->flags & SIGNED)) s += (SInt64)most; v = (UInt64)s & ((1ULL << f->bits) - 1); if (high) v <<= 8 * (wide - used); else if (f->flags & SIGNED && s < 0) v |= ~0ULL << f->bits; }
    for (UInt32 k = 0; k < wide; k++) q[big ? wide - 1 - k : k] = (UInt8)(v >> 8 * k);
  }
}

// From one rate to another, on a straight line between two samples.
typedef struct { double step, at; float last[MOST_CHANNELS]; bool begun; } Rate;

// ---- Player: a thread that asks for sound and passes it on.
typedef OSStatus (^Pull)(UInt32 *flags, const Stamp *when, UInt32 frames, Buffers *into);
typedef struct { Format format; UInt32 frames; _Atomic float volume; Pull pull; pthread_t thread; _Atomic bool running; bool joined; double sample; Rate rate; } Player;

// Passes on frames until all are taken or, unless it is the rest, the player stops.
static bool passed_on(Player *p, const SInt16 *out, size_t count, bool rest) {
  for (size_t done = 0; done < count && (rest || atomic_load(&p->running));) { int k = mxe_sound(1, out + done * 2, count - done); if (k < 0) return false; if (!k) { if (rest) break; usleep(2000); } done += (size_t)k; }
  return true;
}
static void *play(void *x) {
  Player *p = x; pthread_setname_np("sound"); const Format *f = &p->format; UInt32 n = p->frames, count = f->flags & SEPARATE ? f->channels : 1; size_t bytes = (size_t)n * f->frame_bytes;
  UInt8 *memory = calloc(count, bytes); Buffers *b = calloc(1, sizeof(Buffers) + sizeof(Buffer) * count); float *in[2] = {malloc(n * 4), malloc(n * 4)}; size_t most = (size_t)(n * (RATE / f->rate)) + 4; SInt16 *out = malloc(most * 4);
  // The first blocks take a program longest, so the sound begins once the queue can be filled.
  SInt16 *first = malloc((QUEUE + most) * 4); size_t held = 0; bool begins = true; Rate *r = &p->rate; r->step = f->rate / RATE;
  while (memory && b && in[0] && in[1] && out && first && atomic_load(&p->running)) @autoreleasepool {
    int queued = mxe_sound(2, NULL, 0); if (queued < 0) break; queued += (int)held; int limit = QUEUE - (int)most; if (limit < 1024) limit = 1024; if (begins && queued > limit) { begins = false; size_t count = held; held = 0; if (!passed_on(p, first, count, false)) goto end; continue; }
    if (queued > limit) { usleep((useconds_t)((queued - limit) * 1000000LL / RATE) + 500); continue; }
    b->count = count; for (UInt32 i = 0; i < count; i++) b->buffers[i] = (Buffer){f->flags & SEPARATE ? 1 : f->channels, (UInt32)bytes, memory + i * bytes};
    memset(memory, 0, bytes * count); Stamp when = {p->sample, mach_absolute_time() + (UInt64)queued * 1000000000ULL / RATE, 1, 0, {0}, 7, 0}; UInt32 flags = 0; OSStatus e = p->pull(&flags, &when, n, b); if (e || flags & 16) memset(memory, 0, bytes * count); p->sample += n;
    if (!atomic_load(&p->running)) break; float volume = atomic_load(&p->volume);
    for (int c = 0; c < 2; c++) { load(f, b, f->channels > 1 ? (UInt32)c : 0, 0, n, in[c]); for (UInt32 i = 0; i < n; i++) in[c][i] *= volume; }
    // `at` counts from the last sample of the block before, which is number 0.
    if (!r->begun) { r->begun = true; r->at = 1; } size_t made = 0; for (; r->at <= n && made < most; r->at += r->step, made++) { UInt32 i = (UInt32)r->at; float t = (float)(r->at - i); for (int c = 0; c < 2; c++) { float a = i ? in[c][i - 1] : r->last[c], z = i < n ? in[c][i] : a, v = a + (z - a) * t; out[made * 2 + (size_t)c] = isfinite(v) ? (SInt16)lrintf(fminf(fmaxf(v, -1), 1) * 32767) : 0; } }
    r->at -= n; for (int c = 0; c < 2; c++) r->last[c] = in[c][n - 1];
    if (begins) { memcpy(first + held * 2, out, made * 4); held += made; } else if (!passed_on(p, out, made, false)) goto end;
  }
  if (held) passed_on(p, first, held, true); // a sound shorter than the queue
end: free(first); free(memory); free(b); free(in[0]); free(in[1]); free(out); return NULL;
}
static OSStatus player_start(Player *p) {
  if (atomic_load(&p->running)) return 0; if (p->joined) { p->joined = false; pthread_join(p->thread, NULL); } if (mxe_sound(0, NULL, 0) != RATE) return 'nope'; if (!p->frames || p->frames > SLICE) p->frames = 512; p->rate = (Rate){0};
  atomic_store(&p->running, true); if (pthread_create(&p->thread, NULL, play, p)) { atomic_store(&p->running, false); return -1; } p->joined = true; return 0;
}
// From its own callback a player cannot wait for its end. The next start or the end does.
static void player_stop(Player *p) { atomic_store(&p->running, false); if (p->joined && !pthread_equal(pthread_self(), p->thread)) { p->joined = false; pthread_join(p->thread, NULL); } }

// ---- Recorder: a thread that passes on what the microphone hears. AppKit has the
// connection to the desktop, which asks the user. Until then there is silence.
typedef OSStatus (^Hear)(const Stamp *when, UInt32 frames, float *const sides[2]);
typedef struct { double rate; UInt32 frames; Hear hear; pthread_t thread; _Atomic bool running; bool joined; double sample; } Recorder;
// Sound comes in uneven portions, so some is kept back. Too much would be a delay.
enum { RING = 65536, RESERVE = RATE / 25, STALE = RATE / 5 };

static bool microphone(void) { bool (*f)(void) = dlsym(RTLD_DEFAULT, "MXEMicrophone"); return f && f(); }
static const uint32_t *ring_of(bool on) { const uint32_t *(*f)(bool) = dlsym(RTLD_DEFAULT, "MXEListen"); return f ? f(on) : NULL; }
static void *listen_to(void *x) {
  Recorder *l = x; pthread_setname_np("microphone"); UInt32 n = l->frames; float *side[2] = {calloc(n, 4), calloc(n, 4)}; const uint32_t *ring = ring_of(true);
  double step = RATE / l->rate, at = 1, last[2] = {0}, next[2] = {0}; uint32_t tail = 0; bool flows = false; UInt64 length = (UInt64)(n * 1e9 / l->rate), due = mach_absolute_time() + length;
  while (side[0] && side[1] && ring && atomic_load(&l->running)) @autoreleasepool {
    uint32_t need = (uint32_t)(at + n * step) + 1, have = 0; UInt64 now, end = mach_absolute_time() + 100000000;
    for (;;) {
      // A new recording counts from zero again.
      have = __atomic_load_n(ring, __ATOMIC_ACQUIRE) - tail; if (have > RING / 2) { tail += have; have = 0; flows = false; } else if (have > STALE + need) { tail += have - RESERVE - need; have = RESERVE + need; }
      now = mach_absolute_time(); if (!flows && have >= RESERVE + need) flows = true; if (flows ? have >= need || now > end : now >= due) break; if (!atomic_load(&l->running)) goto end; usleep(1000);
    }
    if (flows && have < need) { flows = false; due = now; }
    for (UInt32 i = 0; i < n; i++) {
      if (!flows) { side[0][i] = side[1][i] = 0; continue; }
      for (; at >= 1; at--) { uint32_t f = __atomic_load_n(ring + 16 + (tail++ & (RING - 1)), __ATOMIC_RELAXED); for (int c = 0; c < 2; c++) { last[c] = next[c]; next[c] = (SInt16)(f >> 16 * c) / 32768.; } }
      for (int c = 0; c < 2; c++) side[c][i] = (float)(last[c] + (next[c] - last[c]) * at); at += step;
    }
    due = flows ? now + length : due + length; if (due + 100000000 < now) due = now;
    Stamp when = {l->sample, now > length ? now - length : 0, 1, 0, {0}, 7, 0}; l->sample += n; l->hear(&when, n, side);
  }
end: if (ring) ring_of(false); free(side[0]); free(side[1]); return NULL;
}
static void listener_stop(Recorder *l) { atomic_store(&l->running, false); if (l->joined && !pthread_equal(pthread_self(), l->thread)) { l->joined = false; pthread_join(l->thread, NULL); } }
static OSStatus listener_start(Recorder *l) {
  if (atomic_load(&l->running)) return 0; if (l->joined) { l->joined = false; pthread_join(l->thread, NULL); } if (!microphone()) return 'nope'; if (!l->frames || l->frames > SLICE) l->frames = 512; if (!(l->rate >= 1000)) l->rate = RATE;
  atomic_store(&l->running, true); if (pthread_create(&l->thread, NULL, listen_to, l)) { atomic_store(&l->running, false); return -1; } l->joined = true; return 0;
}
// The two sides in the format of the program. More channels stay silent, a single one is the left side.
static void heard(const Format *f, const Buffers *b, UInt32 from, UInt32 n, float *const side[2]) { static const float none[SLICE]; for (UInt32 c = 0; c < f->channels; c++) store(f, b, c, from, n, c < 2 ? side[c] : none); }
