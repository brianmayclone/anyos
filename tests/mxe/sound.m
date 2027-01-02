// Sound: the device, changing formats, output through a unit, a queue and the device.
// sound denied: the program must not use sound. sound absent: no sound card, the output is silent.
#include "../../system/mxe/small/sound.h"
#include <stdio.h>
#include <string.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef struct { UInt32 selector, scope, element; } Address; typedef struct { UInt32 type, subtype, maker, flags, mask; } Description;
typedef struct { const UInt32 room; void *const data; UInt32 bytes; void *x; } Piece;
extern Boolean AudioObjectHasProperty(UInt32, const Address *);
extern OSStatus AudioObjectGetPropertyData(UInt32, const Address *, UInt32, const void *, UInt32 *, void *), AudioObjectGetPropertyDataSize(UInt32, const Address *, UInt32, const void *, UInt32 *), AudioObjectSetPropertyData(UInt32, const Address *, UInt32, const void *, UInt32, const void *);
extern OSStatus AudioDeviceCreateIOProcID(UInt32, void *, void *, void **), AudioDeviceDestroyIOProcID(UInt32, void *), AudioDeviceStart(UInt32, void *), AudioDeviceStop(UInt32, void *);
extern void *AudioComponentFindNext(void *, const Description *);
extern OSStatus AudioUnitGetPropertyInfo(void *, UInt32, UInt32, UInt32, UInt32 *, Boolean *);
extern OSStatus AudioComponentInstanceNew(void *, void **), AudioComponentInstanceDispose(void *), AudioUnitInitialize(void *), AudioOutputUnitStart(void *), AudioOutputUnitStop(void *), AudioUnitSetProperty(void *, UInt32, UInt32, UInt32, const void *, UInt32), AudioUnitGetProperty(void *, UInt32, UInt32, UInt32, void *, UInt32 *);
extern OSStatus AudioConverterNew(const Format *, const Format *, void **), AudioConverterDispose(void *), AudioConverterFillComplexBuffer(void *, void *, void *, UInt32 *, Buffers *, void *), AudioConverterSetProperty(void *, UInt32, UInt32, const void *), AudioConverterGetProperty(void *, UInt32, UInt32 *, void *), AudioConverterConvertBuffer(void *, UInt32, const void *, UInt32 *, void *);
extern OSStatus AudioQueueNewOutput(const Format *, void *, void *, CFRunLoopRef, CFStringRef, UInt32, void **), AudioQueueAllocateBuffer(void *, UInt32, Piece **), AudioQueueEnqueueBuffer(void *, Piece *, UInt32, const void *), AudioQueueStart(void *, const Stamp *), AudioQueueStop(void *, Boolean), AudioQueueDispose(void *, Boolean), AudioQueueGetProperty(void *, UInt32, void *, UInt32 *);

static OSStatus feed(void *c, UInt32 *n, Buffers *b, void **d, void *x) { // a tone of 441 Hz at 44.1 kHz, one second
  UInt32 *at = x; static float tone[44100]; UInt32 m = MIN(MIN(*n, 1000), 44100 - *at); for (UInt32 i = 0; i < m; i++) tone[*at + i] = sinf((*at + i) * (float)M_PI / 50); b->buffers[0].data = tone + *at; b->buffers[0].bytes = m * 4; *at += m; *n = m; return 0;
}
static void formats(void) {
  Format one = floats(48000, 1, false), two = {48000, 'lpcm', SIGNED | PACKED, 4, 1, 4, 2, 16, 0}, big = {48000, 'lpcm', SIGNED | PACKED | BIG, 3, 1, 3, 1, 24, 0}; void *c = NULL; float in[4] = {0, 0.5f, -1, 1}; SInt16 out[8]; UInt32 n = sizeof out;
  CHECK(!AudioConverterNew(&one, &two, &c) && !AudioConverterConvertBuffer(c, sizeof in, in, &n, out)); CHECK(n == 16 && out[0] == 0 && out[2] == 16384 && out[3] == 16384 && out[4] == -32768 && out[6] == 32767); AudioConverterDispose(c);
  UInt8 bytes[12]; n = sizeof bytes; CHECK(!AudioConverterNew(&one, &big, &c) && !AudioConverterConvertBuffer(c, sizeof in, in, &n, bytes)); CHECK(n == 12 && bytes[3] == 0x40 && bytes[4] == 0 && bytes[6] == 0x80 && bytes[9] == 0x7f && bytes[11] == 0xff); AudioConverterDispose(c);
  float back[4]; n = sizeof back; CHECK(!AudioConverterNew(&big, &one, &c) && !AudioConverterConvertBuffer(c, sizeof bytes, bytes, &n, back)); CHECK(n == 16 && back[1] == 0.5f && back[2] == -1 && back[3] > 0.999f); AudioConverterDispose(c);
  Format slow = floats(44100, 1, false); UInt32 at = 0, total = 0; double worst = 0; CHECK(!AudioConverterNew(&slow, &one, &c));
  for (;;) { float block[777]; Buffers b = {1, {{1, sizeof block, block}}}; n = 777; if (AudioConverterFillComplexBuffer(c, feed, &at, &n, &b, NULL) || !n) break; for (UInt32 i = 0; i < n; i++) worst = fmax(worst, fabs(block[i] - sin((total + i) * 441 * 2 * M_PI / 48000))); total += n; if (n < 777) break; }
  CHECK(total > 47990 && total <= 48000); CHECK(worst < 0.01); AudioConverterDispose(c); Format odd = one; odd.kind = 'xyz '; CHECK(AudioConverterNew(&odd, &one, &c) && !c);
}

// Into AAC and back: a tone on each channel, `RUN` samples long.
typedef struct { SInt64 start; UInt32 frames, bytes; } Place;
enum { RUN = 50000 };
typedef struct { UInt32 channels, at, stop; float block[1000 * 6]; } Tones;
static OSStatus tones(void *c, UInt32 *n, Buffers *b, void **d, void *x) {
  Tones *t = x; UInt32 m = MIN(MIN(*n, 1000), RUN - t->at); if (t->at == t->stop && t->stop) { t->stop = 0; *n = 0; return 'more'; }
  if (t->stop) m = MIN(m, t->stop - t->at);
  for (UInt32 i = 0; i < m; i++) for (UInt32 k = 0; k < t->channels; k++) t->block[i * t->channels + k] = 0.4f * sinf((t->at + i) * 2 * (float)M_PI * 300 * (k + 1) / 48000);
  b->buffers[0].data = t->block; b->buffers[0].bytes = m * t->channels * 4; t->at += m; *n = m; return 0;
}
typedef struct { NSMutableData *all; NSMutableArray *sizes; UInt32 next, at; Place place; } Packets;
static OSStatus packets(void *c, UInt32 *n, Buffers *b, void **d, void *x) {
  Packets *p = x; if (p->next == p->sizes.count) { *n = 0; return 0; } UInt32 size = [p->sizes[p->next++] unsignedIntValue];
  b->buffers[0].data = (UInt8 *)p->all.mutableBytes + p->at; b->buffers[0].bytes = size; p->at += size; p->place = (Place){0, 0, size}; if (d) *d = &p->place; *n = 1; return 0;
}
static void aac(UInt32 channels, UInt32 layout) {
  Format plain = floats(48000, channels, false), coded = {48000, 'aac ', 0, 0, 1024, 0, channels, 0, 0}, told; void *c = NULL; UInt32 n, prime[2] = {0}, rate = 64000 * channels, most = 0; UInt8 cookie[128]; UInt32 cooked = sizeof cookie; Packets p = {[NSMutableData data], [NSMutableArray array]};
  CHECK(!AudioConverterNew(&plain, &coded, &c) && c); if (!c) return; if (layout) CHECK(!AudioConverterSetProperty(c, 'icl ', 4, &layout));
  CHECK(!AudioConverterSetProperty(c, 'brat', 4, &rate)); n = 4; rate = 0; CHECK(!AudioConverterGetProperty(c, 'brat', &n, &rate) && rate == 64000 * channels);
  n = 4; CHECK(!AudioConverterGetProperty(c, 'xops', &n, &most) && most >= 256); n = 8; CHECK(!AudioConverterGetProperty(c, 'prim', &n, prime) && prime[0] >= 1024 && prime[0] < 3000);
  CHECK(!AudioConverterGetProperty(c, 'cmgc', &cooked, cookie) && cooked > 20 && cookie[0] == 3); n = sizeof told; CHECK(!AudioConverterGetProperty(c, 'acod', &n, &told) && told.packet_frames == 1024 && told.rate == 48000);
  Tones t = {channels, 0, 20480}; int waits = 0; UInt8 *out = malloc(3 * most); // the source has nothing for a moment in between
  for (;;) { Place places[3]; Buffers b = {1, {{channels, 3 * most, out}}}; n = 3; OSStatus e = AudioConverterFillComplexBuffer(c, tones, &t, &n, &b, places); for (UInt32 i = 0; i < n; i++) { [p.sizes addObject:@(places[i].bytes)]; [p.all appendBytes:out + places[i].start length:places[i].bytes]; } if (e == 'more') { waits++; continue; } CHECK(!e); if (e || !n) break; }
  free(out); CHECK(waits == 1); CHECK(p.sizes.count >= (RUN + 1023) / 1024 && p.sizes.count < 54); double kbps = p.all.length * 8 / (RUN / 48000.) / 1000; CHECK(kbps > 5 && kbps < 90 * channels); AudioConverterDispose(c); c = NULL;
  Format back = floats(48000, channels, true); Format first = {44100, 'lpcm', SIGNED | PACKED, 2 * channels, 1, 2 * channels, channels, 16, 0}, bad = back; bad.kind = 'xyz '; CHECK(!AudioConverterNew(&coded, &first, &c) && c); if (!c) return; CHECK(AudioConverterSetProperty(c, 'acod', sizeof bad, &bad)); CHECK(!AudioConverterSetProperty(c, 'acod', sizeof back, &back)); n = sizeof told; CHECK(!AudioConverterGetProperty(c, 'acod', &n, &told) && told.rate == 48000 && told.bits == 32); CHECK(!AudioConverterSetProperty(c, 'dmgc', cooked, cookie)); if (layout) CHECK(!AudioConverterSetProperty(c, 'ocl ', 4, &layout));
  static float heard[6][60000]; UInt32 total = 0; Buffers *b = calloc(1, sizeof(Buffers) + 6 * sizeof(Buffer));
  for (;;) { n = 700; b->count = channels; for (UInt32 k = 0; k < channels; k++) b->buffers[k] = (Buffer){1, n * 4, heard[k] + total}; if (AudioConverterFillComplexBuffer(c, packets, &p, &n, b, NULL) || !n) break; total += n; if (total > 59000) break; }
  free(b); CHECK(total >= RUN + prime[0] - 1024 && total <= RUN + prime[0] + 2048); AudioConverterDispose(c);
  for (UInt32 k = 0; k < channels; k++) { double wrong = 0, whole = 0; for (UInt32 i = 4000; i < 44000; i++) { double s = 0.4 * sin(i * 2 * M_PI * 300 * (k + 1) / 48000), h = heard[k][i + prime[0]]; wrong += (h - s) * (h - s); whole += s * s; } if (channels == 6 && k == (layout ? 3 : 5)) continue; CHECK(wrong / whole < 0.01); if (wrong / whole >= 0.01) printf("channel %u of %u: %g\n", k, channels, wrong / whole); }
}

typedef struct { double at, rate, hertz; _Atomic int calls; bool wrong; } Tone;
static OSStatus render(void *x, UInt32 *flags, const Stamp *t, UInt32 bus, UInt32 n, Buffers *b) {
  Tone *w = x; if (b->count != 2 || b->buffers[0].bytes != n * 4 || t->sample != w->at || !(t->flags & 3)) w->wrong = true;
  for (UInt32 i = 0; i < n; i++) ((float *)b->buffers[0].data)[i] = ((float *)b->buffers[1].data)[i] = 0.5f * sinf((float)fmod((w->at + i) * w->hertz / w->rate, 1) * 2 * (float)M_PI); w->at += n; atomic_fetch_add(&w->calls, 1); return 0;
}
static OSStatus direct(UInt32 d, const Stamp *now, const Buffers *in, const Stamp *t, Buffers *b, const Stamp *when, void *x) {
  Tone *w = x; UInt32 n = b->buffers[0].bytes / 8; if (b->count != 1 || b->buffers[0].channels != 2 || when->host < now->host) w->wrong = true;
  for (UInt32 i = 0; i < n; i++) for (int c = 0; c < 2; c++) ((float *)b->buffers[0].data)[i * 2 + (UInt32)c] = 0.5f * sinf((float)fmod((w->at + i) * w->hertz / w->rate, 1) * 2 * (float)M_PI); w->at += n; atomic_fetch_add(&w->calls, 1); return 0;
}
static int finished; static void used(void *x, void *q, Piece *p) { finished++; }

// Lists of universal MIDI packets: events of one time share a packet.
#include <dlfcn.h>
#pragma pack(push, 4)
typedef struct { uint64_t time; uint32_t count, words[64]; } Words;
#pragma pack(pop)
static void universal(void) {
  void *l = dlopen("/System/Library/Frameworks/CoreMIDI.framework/CoreMIDI", RTLD_NOW); CHECK(l); if (!l) return;
  Words *(*begin)(void *, int32_t) = dlsym(l, "MIDIEventListInit"); Words *(*add)(void *, unsigned long, Words *, uint64_t, unsigned long, const uint32_t *) = dlsym(l, "MIDIEventListAdd"); CHECK(begin && add); if (!begin || !add) return;
  uint32_t room[24], note[] = {0x20903c7f}, off[] = {0x20803c00}; Words *p = begin(room, 1); CHECK((void *)p == room + 2 && room[1] == 0);
  p = add(room, sizeof room, p, 5, 1, note); p = add(room, sizeof room, p, 5, 1, off); CHECK(room[1] == 1 && p->count == 2 && p->words[1] == off[0]);
  Words *q = add(room, sizeof room, p, 6, 1, off); CHECK(room[1] == 2 && (uint32_t *)q == p->words + 2 && q->time == 6);
  uint32_t many[16] = {0}; CHECK(!add(room, sizeof room, q, 7, 16, many) && room[1] == 2);
}

int main(int argc, char **argv) {
  @autoreleasepool {
    formats(); aac(1, 0); aac(2, 0); aac(6, 0); aac(6, 121 << 16 | 6); Address a = {'dOut', 'glob', 0}; UInt32 d = 0, n = 4; CHECK(!AudioObjectGetPropertyData(1, &a, 0, NULL, &n, &d));
    const bool denied = argc > 1 && !strcmp(argv[1], "denied");
    const bool absent = argc > 1 && !strcmp(argv[1], "absent");
    if (denied) CHECK(!d);
    if (absent) CHECK(d && !mxe_sound(3, NULL, 0));
    if (!d) {
      CHECK(!AudioComponentFindNext(NULL, &(Description){'auou'}));
      UInt32 input = 0, ids[2] = {0};
      a.selector = 'dIn '; n = sizeof input;
      CHECK(!AudioObjectGetPropertyData(1, &a, 0, NULL, &n, &input));
      a.selector = 'dev#';
      CHECK(AudioObjectHasProperty(1, &a));
      if (denied) CHECK(!input);
      const bool refused = denied || (!input && mxe_sound(0, NULL, 0) == SOUND_DENIED);
      const OSStatus expected = refused ? '!hog' : 0;
      n = 123;
      CHECK(AudioObjectGetPropertyDataSize(1, &a, 0, NULL, &n) == expected);
      CHECK(n == (expected ? 123 : input ? sizeof input : 0));
      n = sizeof ids;
      CHECK(AudioObjectGetPropertyData(1, &a, 0, NULL, &n, ids) == expected);
      CHECK(n == (expected ? sizeof ids : input ? sizeof input : 0) && ids[0] == input);
      printf("sound: no output, %d checks, %d failures\n", checks, failures); return failures != 0;
    }
    a.selector = 'dev#'; UInt32 list[4] = {0}; CHECK(!AudioObjectGetPropertyDataSize(1, &a, 0, NULL, &n) && n == 4); CHECK(!AudioObjectGetPropertyData(1, &a, 0, NULL, &n, list) && list[0] == d);
    CFStringRef name = NULL; a.selector = 'lnam'; n = 8; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &name) && name && CFStringGetLength(name)); if (name) CFRelease(name); char text[4]; a.selector = 'name'; n = 4; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, text) && !text[3]);
    Buffers b; a = (Address){'slay', 'outp', 0}; n = sizeof b; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &b) && b.count == 1 && b.buffers[0].channels == 2); a.scope = 'inpt'; n = sizeof b; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &b) && b.count == 0);
    Float64 rate = 0; a = (Address){'nsrt', 'glob', 0}; n = 8; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &rate) && rate == 48000); a.selector = 'xxxx'; n = 8; CHECK(AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &rate) == 'who?'); a.selector = 'fsiz'; UInt32 size = 256; CHECK(!AudioObjectSetPropertyData(d, &a, 0, NULL, 4, &size)); a.selector = 'rnlp'; void *loop = NULL; CHECK(!AudioObjectSetPropertyData(1, &a, 0, NULL, 8, &loop));

    // Half a second each: 441 Hz at 44.1 kHz, then a queue with 1 kHz, then the device with 2 kHz.
    void *part = AudioComponentFindNext(NULL, &(Description){'auou', 'def ', 'appl', 0, 0}), *u = NULL; CHECK(part && !AudioComponentInstanceNew(part, &u) && u); Format f = floats(44100, 2, true); CHECK(!AudioUnitSetProperty(u, 8, 1, 0, &f, sizeof f));
    Tone t = {0, 44100, 441}; struct { void *f, *x; } call = {render, &t}; CHECK(!AudioUnitSetProperty(u, 23, 1, 0, &call, sizeof call));
    UInt32 layout[9], bytes = 0; Boolean settable; CHECK(!AudioUnitGetPropertyInfo(u, 19, 2, 0, &bytes, &settable) && bytes == 32); memset(layout, 0xff, sizeof layout); CHECK(!AudioUnitGetProperty(u, 19, 2, 0, layout, &bytes) && bytes == 32 && layout[0] == (101 << 16 | 2) && !layout[1] && !layout[2] && layout[8] == ~0u);
    bytes = 12; CHECK(!AudioUnitGetProperty(u, 19, 2, 0, layout, &bytes) && bytes == 12); bytes = 8; CHECK(AudioUnitGetProperty(u, 19, 2, 0, layout, &bytes));
    CHECK(AudioOutputUnitStart(u)); CHECK(!AudioUnitInitialize(u) && !AudioOutputUnitStart(u)); NSDate *since = [NSDate date]; UInt32 on = 0; n = 4; CHECK(!AudioUnitGetProperty(u, 2001, 0, 0, &on, &n) && on);
    usleep(500000); CHECK(!AudioOutputUnitStop(u)); double most = -since.timeIntervalSinceNow * 44100; int calls = atomic_load(&t.calls); usleep(50000); CHECK(calls == atomic_load(&t.calls)); CHECK(!t.wrong); CHECK(t.at > most - 4000 && t.at < most + 11000); if (!(t.at > most - 4000 && t.at < most + 11000)) printf("%g frames in the time of %g\n", t.at, most); CHECK(!AudioComponentInstanceDispose(u));

    Format s = {48000, 'lpcm', SIGNED | PACKED, 2, 1, 2, 1, 16, 0}; void *q = NULL; CHECK(!AudioQueueNewOutput(&s, used, NULL, CFRunLoopGetCurrent(), NULL, 0, &q)); for (int k = 0; k < 5; k++) { Piece *p = NULL; CHECK(!AudioQueueAllocateBuffer(q, 9600, &p)); for (int i = 0; i < 4800; i++) ((SInt16 *)p->data)[i] = (SInt16)(16000 * sin((k * 4800 + i) * 2 * M_PI / 48)); p->bytes = 9600; CHECK(!AudioQueueEnqueueBuffer(q, p, 0, NULL)); }
    CHECK(!AudioQueueStart(q, NULL) && !AudioQueueStop(q, false)); for (int i = 0; i < 40; i++) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false); on = 1; n = 4; AudioQueueGetProperty(q, 'aqrn', &on, &n); if (!on && finished == 5) break; } CHECK(finished == 5); CHECK(!on); CHECK(!AudioQueueDispose(q, true));

    Tone w = {0, 48000, 2000}; void *proc = NULL; CHECK(!AudioDeviceCreateIOProcID(d, direct, &w, &proc) && proc); NSDate *from = [NSDate date]; CHECK(!AudioDeviceStart(d, proc)); usleep(500000); CHECK(!AudioDeviceStop(d, proc)); double heard = -from.timeIntervalSinceNow * 48000; CHECK(!w.wrong); CHECK(w.at > heard - 4000 && w.at < heard + 12000); if (!(w.at > heard - 4000 && w.at < heard + 12000)) printf("%g frames in the time of %g\n", w.at, heard); CHECK(!AudioDeviceDestroyIOProcID(d, proc));
  }
  universal();
  printf("sound: %d checks, %d failures\n", checks, failures); return failures != 0;
}
