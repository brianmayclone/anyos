// Recording through a unit, a queue and the device. The test bench hears a tone of
// 1 kHz, on the right side upside down. The desktop has to allow each recording. One
// that begins within two seconds after another goes on without a question.
#include "../../system/mxe/small/sound.h"
#import <AppKit/AppKit.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef struct { UInt32 selector, scope, element; } Address; typedef struct { UInt32 type, subtype, maker, flags, mask; } Description;
typedef struct { const UInt32 room; void *const data; UInt32 bytes; void *x; } Piece; typedef struct { void *f, *x; } Callback;
extern OSStatus AudioObjectGetPropertyData(UInt32, const Address *, UInt32, const void *, UInt32 *, void *), AudioDeviceCreateIOProcID(UInt32, void *, void *, void **), AudioDeviceDestroyIOProcID(UInt32, void *), AudioDeviceStart(UInt32, void *), AudioDeviceStop(UInt32, void *);
extern void *AudioComponentFindNext(void *, const Description *);
extern OSStatus AudioComponentInstanceNew(void *, void **), AudioComponentInstanceDispose(void *), AudioUnitInitialize(void *), AudioOutputUnitStart(void *), AudioOutputUnitStop(void *), AudioUnitSetProperty(void *, UInt32, UInt32, UInt32, const void *, UInt32), AudioUnitGetProperty(void *, UInt32, UInt32, UInt32, void *, UInt32 *), AudioUnitRender(void *, UInt32 *, const Stamp *, UInt32, UInt32, Buffers *);
extern OSStatus AudioQueueNewInput(const Format *, void *, void *, CFRunLoopRef, CFStringRef, UInt32, void **), AudioQueueAllocateBuffer(void *, UInt32, Piece **), AudioQueueEnqueueBuffer(void *, Piece *, UInt32, const void *), AudioQueueStart(void *, const Stamp *), AudioQueueStop(void *, Boolean), AudioQueueDispose(void *, Boolean);

// What was heard: from the first sound on, rising edges and the longest silence.
typedef struct { _Atomic int calls; double rate, peak; long begun, frames, edges, quiet, gap; float last; bool wrong; void *unit; } Ear;
static void hear(Ear *e, float left, float right) {
  float a = fabsf(left); e->peak = fmax(e->peak, a); if (a > 0.05f && !e->begun) e->begun = 1; if (!e->begun) return; e->frames++; if (e->last < 0 && left >= 0) e->edges++; e->last = left; if (a < 0.001f) e->quiet++; else e->quiet = 0; e->gap = MAX(e->gap, e->quiet); if (fabsf(left + right) > 0.001f) e->wrong = true;
}
static bool good(Ear *e, const char *name) {
  double hertz = e->frames ? e->edges * e->rate / e->frames : 0; bool y = !e->wrong && e->peak > 0.1 && hertz > 980 && hertz < 1020 && e->gap < e->rate / 50; if (!y) printf("%s: %d calls, %ld frames, %g Hz, peak %g, gap %ld, wrong %d\n", name, e->calls, e->frames, hertz, e->peak, e->gap, e->wrong); return y;
}
static OSStatus arrived(void *x, UInt32 *flags, const Stamp *t, UInt32 bus, UInt32 n, Buffers *none) {
  Ear *e = x; Buffers b = {1, {{1, 0, NULL}}}; if (bus != 1 || AudioUnitRender(e->unit, flags, t, bus, n, &b) || b.buffers[0].bytes != n * 2) { e->wrong = true; return 0; } SInt16 *s = b.buffers[0].data; for (UInt32 i = 0; i < n; i++) hear(e, s[i] / 32768.f, -s[i] / 32768.f); atomic_fetch_add(&e->calls, 1); return 0;
}
static OSStatus direct(UInt32 d, const Stamp *now, const Buffers *in, const Stamp *t, Buffers *out, const Stamp *when, void *x) {
  Ear *e = x; if (in->count != 1 || in->buffers[0].channels != 2 || out->count || t->host > now->host) { e->wrong = true; return 0; } const float *f = in->buffers[0].data; for (UInt32 i = 0; i < in->buffers[0].bytes / 8; i++) hear(e, f[2 * i], f[2 * i + 1]); atomic_fetch_add(&e->calls, 1); return 0;
}
static void filled(void *x, void *q, Piece *p, const Stamp *t, UInt32 n, const void *none) { Ear *e = x; const SInt16 *s = p->data; if (n * 4 != p->bytes) e->wrong = true; for (UInt32 i = 0; i < n; i++) hear(e, s[2 * i] / 32768.f, s[2 * i + 1] / 32768.f); atomic_fetch_add(&e->calls, 1); AudioQueueEnqueueBuffer(q, p, 0, NULL); }
// The user can take a while to allow it.
static void wait(Ear *e) { for (int i = 0; i < 600 && e->frames < e->rate; i++) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false); }

int main(int argc, char **argv) {
  @autoreleasepool {
    [NSApplication sharedApplication]; Address a = {'dIn ', 'glob', 0}; UInt32 d = 0, n = 4, v = 1; CHECK(!AudioObjectGetPropertyData(1, &a, 0, NULL, &n, &d));
    Format one = {44100, 'lpcm', SIGNED | PACKED, 2, 1, 2, 1, 16, 0}, two = {48000, 'lpcm', SIGNED | PACKED, 4, 1, 4, 2, 16, 0}; void *part = AudioComponentFindNext(NULL, &(Description){'auou', 'ahal', 'appl', 0, 0}), *u = NULL, *q = NULL;
    if (!d) { CHECK(!microphone()); CHECK(AudioQueueNewInput(&two, filled, NULL, NULL, NULL, 0, &q) && !q); if (part && !AudioComponentInstanceNew(part, &u)) { CHECK(AudioUnitSetProperty(u, 2003, 1, 1, &v, 4)); AudioComponentInstanceDispose(u); } printf("record: no microphone, %d checks, %d failures\n", checks, failures); return failures != 0; }
    UInt32 list[4] = {0}; a.selector = 'dev#'; n = sizeof list; CHECK(!AudioObjectGetPropertyData(1, &a, 0, NULL, &n, list) && list[n / 4 - 1] == d); CFStringRef name = NULL; a.selector = 'lnam'; n = 8; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &name) && name); if (name) CFRelease(name);
    Buffers b; a = (Address){'slay', 'inpt', 0}; n = sizeof b; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &b) && b.count == 1 && b.buffers[0].channels == 2); a.scope = 'outp'; n = sizeof b; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &b) && !b.count); a = (Address){'stm#', 'inpt', 0}; UInt32 stream = 0; n = 4; CHECK(!AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &stream)); a.selector = 'sdir'; n = 4; v = 0; CHECK(!AudioObjectGetPropertyData(stream, &a, 0, NULL, &n, &v) && v == 1);

    // The unit: mono at 44.1 kHz.
    CHECK(part && !AudioComponentInstanceNew(part, &u) && u); v = 1; CHECK(!AudioUnitSetProperty(u, 2003, 1, 1, &v, 4)); v = 0; CHECK(!AudioUnitSetProperty(u, 2003, 2, 0, &v, 4)); CHECK(!AudioUnitSetProperty(u, 2000, 0, 0, &d, 4)); CHECK(!AudioUnitSetProperty(u, 8, 2, 1, &one, sizeof one)); Format f = {0}; n = sizeof f; CHECK(!AudioUnitGetProperty(u, 8, 2, 1, &f, &n) && f.rate == 44100 && f.channels == 1); n = sizeof f; CHECK(!AudioUnitGetProperty(u, 8, 1, 1, &f, &n) && f.rate == 48000 && f.channels == 2);
    Ear e = {.rate = 44100, .unit = u}; Callback call = {arrived, &e}; CHECK(!AudioUnitSetProperty(u, 2005, 0, 0, &call, sizeof call)); CHECK(!AudioUnitInitialize(u) && !AudioOutputUnitStart(u)); // With an argument, the user refuses. The program hears silence at the usual speed.
    if (argc > 1) { NSDate *from = [NSDate date]; CFRunLoopRunInMode(kCFRunLoopDefaultMode, atof(argv[1]), false); double blocks = -from.timeIntervalSinceNow * 48000 / 512; CHECK(!AudioOutputUnitStop(u) && !AudioComponentInstanceDispose(u)); CHECK(!e.frames && !e.wrong && e.calls > blocks * .8 && e.calls < blocks * 1.1 + 2); printf("record: silence, %d checks, %d failures\n", checks, failures); return failures != 0; }
    wait(&e); CHECK(!AudioOutputUnitStop(u)); int calls = atomic_load(&e.calls); usleep(50000); CHECK(calls == atomic_load(&e.calls)); CHECK(good(&e, "unit")); UInt32 flags = 0; SInt16 s[64]; Buffers late = {1, {{1, sizeof s, s}}}; Stamp t = {0}; CHECK(AudioUnitRender(u, &flags, &t, 1, 64, &late)); CHECK(!AudioComponentInstanceDispose(u));

    // The queue gives its last piece back unfilled.
    e = (Ear){.rate = 48000}; CHECK(!AudioQueueNewInput(&two, filled, &e, CFRunLoopGetCurrent(), NULL, 0, &q) && q); for (int i = 0; i < 3; i++) { Piece *p = NULL; CHECK(!AudioQueueAllocateBuffer(q, 9600, &p) && !AudioQueueEnqueueBuffer(q, p, 0, NULL)); } CHECK(!AudioQueueStart(q, NULL)); wait(&e); CHECK(!AudioQueueStop(q, true)); CHECK(good(&e, "queue")); CHECK(!AudioQueueDispose(q, true)); CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, false);

    usleep(3000000); e = (Ear){.rate = 48000}; void *proc = NULL; CHECK(!AudioDeviceCreateIOProcID(d, direct, &e, &proc) && proc); CHECK(!AudioDeviceStart(d, proc)); wait(&e); CHECK(!AudioDeviceStop(d, proc)); CHECK(good(&e, "device")); CHECK(!AudioDeviceDestroyIOProcID(d, proc));
  }
  printf("record: %d checks, %d failures\n", checks, failures); return failures != 0;
}
