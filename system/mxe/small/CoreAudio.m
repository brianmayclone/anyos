// Sound devices: the output and the microphone of the desktop, if it has them.
#include "sound.h"
typedef struct { UInt32 selector, scope, element; } Address; enum { SYSTEM = 1, DEVICE, STREAM, MICROPHONE, HEARING, UNKNOWN = 'who?', NO_OBJECT = '!obj', NO_DEVICE = '!dev', SIZE = '!siz' };
typedef OSStatus (*Listener)(UInt32, UInt32, const Address *, void *); typedef void (^ListenerBlock)(UInt32, const Address *);
typedef struct Watch { struct Watch *next; UInt32 object; Address what; Listener call; void *x; ListenerBlock block; dispatch_queue_t queue; } Watch;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static Watch *watches; static _Atomic UInt32 frames = 512; static _Atomic int playing, listening;
static bool present(void) { return mxe_sound(0, NULL, 0) == RATE; }

// Writes the value of a property, at most 256 bytes, and returns its length. A
// text belongs to the caller, so `give` tells if one is wanted.
static int value(UInt32 o, const Address *a, const void *key, UInt8 *out, bool give) {
  const int output = mxe_sound(0, NULL, 0);
  bool there = output == RATE, in = a->scope == 'inpt', mic = o == MICROPHONE || o == HEARING, hears = o == SYSTEM || mic ? microphone() : false, none = mic ? a->scope == 'outp' : in; UInt32 *u = (UInt32 *)out; Float64 *d = (Float64 *)out; Format f = floats(RATE, 2, false); const char *t = NULL; bool text = false;
#define NUMBER(v) (u[0] = (UInt32)(v), 4)
  if (o < SYSTEM || o > HEARING || (o != SYSTEM && !(mic ? hears : there))) return NO_OBJECT; if (a->selector == 'clas') return NUMBER(o == SYSTEM ? 'asys' : o == DEVICE || o == MICROPHONE ? 'adev' : 'astr'); if (a->selector == 'stdv') return NUMBER(o == SYSTEM ? 0 : o == DEVICE || o == MICROPHONE ? SYSTEM : o - 1);
  if (o == SYSTEM) switch (a->selector) {
    case 'dev#':
      // An inaccessible list is different from an accessible, empty one.
      if (output == SOUND_DENIED && !hears) return '!hog';
      // fall through
    case 'ownd': if (there) u[0] = DEVICE; if (hears) u[there] = MICROPHONE; return 4 * (there + hears); case 'dOut': case 'sOut': return NUMBER(there ? DEVICE : 0); case 'dIn ': return NUMBER(hears ? MICROPHONE : 0); case 'plg#': case 'box#': case 'grup': return 0;
    case 'uidd': { CFStringRef s = key ? *(const CFStringRef *)key : NULL; return NUMBER(there && s && CFEqual(s, CFSTR("org.anyos.sound")) ? DEVICE : hears && s && CFEqual(s, CFSTR("org.anyos.microphone")) ? MICROPHONE : 0); } }
  else if (o == DEVICE || o == MICROPHONE) switch (a->selector) {
    case 'lnam': text = true; case 'name': t = mic ? "Microphone" : mxe_sound(3, NULL, 0) ? "Sound Output" : "No Sound Device"; break; case 'lmak': text = true; case 'makr': t = "anyOS"; break; case 'uid ': case 'muid': text = true; t = mic ? "org.anyos.microphone" : "org.anyos.sound"; break;
    case 'lchn': text = true; case 'chnm': if (none || a->element < 1 || a->element > 2) return UNKNOWN; t = a->element == 1 ? "Left" : "Right"; break;
    case 'nsrt': case 'asrt': d[0] = RATE; return 8; case 'nsr#': d[0] = d[1] = RATE; return 16; case 'fsiz': return NUMBER(atomic_load(&frames)); case 'fsz#': d[0] = 64; d[1] = SLICE; return 16;
    case 'ltnc': return NUMBER(none ? 0 : mic ? RESERVE : QUEUE); case 'saft': case 'hidn': return NUMBER(0); case 'tran': return NUMBER('bltn'); case 'livn': return NUMBER(1); case 'dflt': return NUMBER(!none); case 'sflt': return NUMBER(!none && !mic); case 'goin': case 'gone': return NUMBER(atomic_load(mic ? &listening : &playing) > 0); case 'oink': return NUMBER(-1); case 'akin': return NUMBER(o);
    case 'cntl': return 0; case 'stm#': case 'ownd': return none ? 0 : NUMBER(o + 1); case 'dch2': u[0] = 1; u[1] = 2; return 8; case 'sfmt': if (none) return UNKNOWN; memcpy(out, &f, sizeof f); return sizeof f;
    case 'slay': { Buffers *b = (Buffers *)out; memset(b, 0, sizeof *b); b->count = !none; if (none) return 8; b->buffers[0] = (Buffer){2, atomic_load(&frames) * 8, NULL}; return sizeof *b; } }
  else switch (a->selector) {
    case 'sdir': return NUMBER(mic); case 'schn': return NUMBER(1); case 'term': return NUMBER(mic ? 'micr' : 'spkr'); case 'ltnc': return NUMBER(0); case 'sact': return NUMBER(1);
    case 'sfmt': case 'pft ': memcpy(out, &f, sizeof f); return sizeof f; case 'sfma': case 'pfta': memcpy(out, &f, sizeof f); d[5] = d[6] = RATE; return sizeof f + 16; }
  if (!t) return UNKNOWN; if (!text) { strcpy((char *)out, t); return (int)strlen(t) + 1; } CFStringRef s = give ? CFStringCreateWithCString(NULL, t, kCFStringEncodingUTF8) : NULL; memcpy(out, &s, 8); return 8;
}
// Lengths are small, errors are four letters.
#define FAILED(n) ((n) < 0 || (n) > 256)
Boolean AudioObjectHasProperty(UInt32 o, const Address *a) { UInt8 b[256]; if (!a) return false; int n = value(o, a, NULL, b, false); return n == '!hog' || !FAILED(n); }
OSStatus AudioObjectIsPropertySettable(UInt32 o, const Address *a, Boolean *y) { if (!AudioObjectHasProperty(o, a)) return UNKNOWN; if (y) *y = (o == DEVICE || o == MICROPHONE) && (a->selector == 'fsiz' || a->selector == 'nsrt'); return 0; }
OSStatus AudioObjectGetPropertyDataSize(UInt32 o, const Address *a, UInt32 q, const void *k, UInt32 *size) { UInt8 b[256]; if (!a || !size) return -50; int n = value(o, a, q >= 8 ? k : NULL, b, false); if (FAILED(n)) return n; *size = (UInt32)n; return 0; }
OSStatus AudioObjectGetPropertyData(UInt32 o, const Address *a, UInt32 q, const void *k, UInt32 *size, void *out) {
  _Alignas(8) UInt8 b[256]; if (!a || !size || (!out && *size)) return -50; const void *key = q >= 8 ? k : NULL; int n = value(o, a, key, b, false); if (FAILED(n)) return n; bool list = a->selector == 'name' || a->selector == 'makr' || a->selector == 'chnm'; if (*size < (UInt32)n && !list) return SIZE;
  n = value(o, a, key, b, true); if (FAILED(n)) return n; UInt32 m = *size < (UInt32)n ? *size : (UInt32)n; memcpy(out, b, m); if (list && m) ((char *)out)[m - 1] = 0; *size = m; return 0;
}
static void changed(UInt32 o, UInt32 selector) {
  Address a = {selector, 'glob', 0}; Watch found[32]; int n = 0; pthread_mutex_lock(&lock); for (Watch *w = watches; w && n < 32; w = w->next) if (w->object == o && (w->what.selector == selector || w->what.selector == '****')) { found[n] = *w; if (found[n].block) found[n].block = [found[n].block retain]; n++; } pthread_mutex_unlock(&lock);
  for (int i = 0; i < n; i++) { ListenerBlock b = found[i].block; if (!b) { found[i].call(o, 1, &a, found[i].x); continue; } if (found[i].queue) dispatch_async(found[i].queue, ^{ b(1, &a); }); else b(1, &a); [b release]; }
}
OSStatus AudioObjectSetPropertyData(UInt32 o, const Address *a, UInt32 q, const void *k, UInt32 size, const void *in) {
  if (!a || !in) return -50; if (o == SYSTEM && a->selector == 'rnlp') return 0; if (!AudioObjectHasProperty(o, a)) return UNKNOWN; if (o != DEVICE && o != MICROPHONE) return 'nope';
  if (a->selector == 'fsiz') { if (size < 4) return SIZE; UInt32 n; memcpy(&n, in, 4); if (n < 64) n = 64; if (n > SLICE) n = SLICE; if (atomic_exchange(&frames, n) != n) { changed(DEVICE, 'fsiz'); changed(MICROPHONE, 'fsiz'); } return 0; }
  if (a->selector == 'nsrt') { Float64 r; if (size < 8) return SIZE; memcpy(&r, in, 8); return r == RATE ? 0 : '!dat'; } return 'nope';
}
static OSStatus watch(UInt32 o, const Address *a, Listener f, void *x, dispatch_queue_t q, ListenerBlock b) { if (!a || (!f && !b)) return -50; Watch *w = malloc(sizeof *w); *w = (Watch){NULL, o, *a, f, x, b ? Block_copy(b) : NULL, q}; if (q) dispatch_retain(q); pthread_mutex_lock(&lock); w->next = watches; watches = w; pthread_mutex_unlock(&lock); return 0; }
static OSStatus unwatch(UInt32 o, const Address *a, Listener f, void *x) { if (!a) return -50; Watch *old = NULL; pthread_mutex_lock(&lock); for (Watch **w = &watches; *w; w = &(*w)->next) if ((*w)->object == o && (*w)->what.selector == a->selector && (*w)->call == f && (*w)->x == x) { old = *w; *w = old->next; break; } pthread_mutex_unlock(&lock); if (old) { if (old->block) Block_release(old->block); if (old->queue) dispatch_release(old->queue); free(old); } return 0; }
OSStatus AudioObjectAddPropertyListener(UInt32 o, const Address *a, Listener f, void *x) { return watch(o, a, f, x, NULL, NULL); } OSStatus AudioObjectRemovePropertyListener(UInt32 o, const Address *a, Listener f, void *x) { return unwatch(o, a, f, x); }
// The block itself names the entry, because its copy has another address.
OSStatus AudioObjectAddPropertyListenerBlock(UInt32 o, const Address *a, dispatch_queue_t q, ListenerBlock b) { return b ? watch(o, a, NULL, ((void **)b)[2], q, b) : -50; } OSStatus AudioObjectRemovePropertyListenerBlock(UInt32 o, const Address *a, dispatch_queue_t q, ListenerBlock b) { return b ? unwatch(o, a, NULL, ((void **)b)[2]) : -50; }

// The interface from before 10.6.
static Address old(UInt32 channel, Boolean input, UInt32 p) { return (Address){p, input ? 'inpt' : 'outp', channel}; }
OSStatus AudioHardwareGetProperty(UInt32 p, UInt32 *n, void *out) { Address a = {p, 'glob', 0}; return AudioObjectGetPropertyData(SYSTEM, &a, 0, NULL, n, out); } OSStatus AudioHardwareGetPropertyInfo(UInt32 p, UInt32 *n, Boolean *w) { Address a = {p, 'glob', 0}; UInt32 m; if (w) *w = false; return AudioObjectGetPropertyDataSize(SYSTEM, &a, 0, NULL, n ? n : &m); } OSStatus AudioHardwareSetProperty(UInt32 p, UInt32 n, const void *in) { return p == 'rnlp' ? 0 : UNKNOWN; }
OSStatus AudioDeviceGetProperty(UInt32 d, UInt32 c, Boolean i, UInt32 p, UInt32 *n, void *out) { Address a = old(c, i, p); return AudioObjectGetPropertyData(d, &a, 0, NULL, n, out); } OSStatus AudioDeviceGetPropertyInfo(UInt32 d, UInt32 c, Boolean i, UInt32 p, UInt32 *n, Boolean *w) { Address a = old(c, i, p); UInt32 m; if (w) AudioObjectIsPropertySettable(d, &a, w); return AudioObjectGetPropertyDataSize(d, &a, 0, NULL, n ? n : &m); }
OSStatus AudioDeviceSetProperty(UInt32 d, const Stamp *t, UInt32 c, Boolean i, UInt32 p, UInt32 n, const void *in) { Address a = old(c, i, p); return AudioObjectSetPropertyData(d, &a, 0, NULL, n, in); } OSStatus AudioStreamGetProperty(UInt32 s, UInt32 c, UInt32 p, UInt32 *n, void *out) { Address a = {p, 'glob', c}; return AudioObjectGetPropertyData(s, &a, 0, NULL, n, out); }

// ---- A program can also exchange sound with a device directly.
typedef OSStatus (*Proc)(UInt32, const Stamp *, const Buffers *, const Stamp *, Buffers *, const Stamp *, void *); typedef struct { UInt32 magic, device; Proc call; void *x; Player player; Recorder listener; } Work;
static OSStatus make(UInt32 d, Proc f, void *x, void **out) {
  if (!f || !out) return -50; *out = NULL; if (d == MICROPHONE ? !microphone() : !present()) return NO_DEVICE; Work *w = calloc(1, sizeof *w); w->magic = 'work'; w->device = d; w->call = f; w->x = x; w->player.format = floats(RATE, 2, false); atomic_store(&w->player.volume, 1);
  w->player.pull = Block_copy(^OSStatus(UInt32 *flags, const Stamp *when, UInt32 n, Buffers *b) { /* A thread that was held up must not report a sound for the past. */ Stamp now = *when; UInt64 t = mach_absolute_time(); if (t < now.host) now.host = t; Buffers none = {0}; return w->call(DEVICE, &now, &none, &now, b, when, w->x); });
  if (d == MICROPHONE) w->listener.hear = Block_copy(^OSStatus(const Stamp *when, UInt32 n, float *const side[2]) {
    static _Thread_local float both[SLICE * 2]; for (UInt32 i = 0; i < n; i++) { both[2 * i] = side[0][i]; both[2 * i + 1] = side[1][i]; }
    Stamp now = *when; now.host = mach_absolute_time(); Buffers in = {1, {{2, n * 8, both}}}, none = {0}; return w->call(MICROPHONE, &now, &in, when, &none, &now, w->x); });
  *out = w; return 0;
}
#define WORK(p) Work *w = p; if (!w || w->magic != 'work' || w->device != d) return NO_OBJECT; bool mic = d == MICROPHONE;
OSStatus AudioDeviceCreateIOProcID(UInt32 d, Proc f, void *x, void **out) { return d == DEVICE || d == MICROPHONE ? make(d, f, x, out) : NO_OBJECT; } OSStatus AudioDeviceDestroyIOProcID(UInt32 d, void *p) { WORK(p) if (atomic_load(mic ? &w->listener.running : &w->player.running)) atomic_fetch_sub(mic ? &listening : &playing, 1); player_stop(&w->player); listener_stop(&w->listener); if (w->player.joined) pthread_detach(w->player.thread); else if (w->listener.joined) pthread_detach(w->listener.thread); else { Block_release(w->player.pull); if (w->listener.hear) Block_release(w->listener.hear); w->magic = 0; free(w); } return 0; }
OSStatus AudioDeviceStart(UInt32 d, void *p) { WORK(p) if (atomic_load(mic ? &w->listener.running : &w->player.running)) return 0; w->player.frames = w->listener.frames = atomic_load(&frames); OSStatus e = mic ? listener_start(&w->listener) : player_start(&w->player); if (!e) { atomic_fetch_add(mic ? &listening : &playing, 1); changed(d, 'goin'); } return e; }
OSStatus AudioDeviceStop(UInt32 d, void *p) { WORK(p) if (!atomic_load(mic ? &w->listener.running : &w->player.running)) return 0; if (mic) listener_stop(&w->listener); else player_stop(&w->player); atomic_fetch_sub(mic ? &listening : &playing, 1); changed(d, 'goin'); return 0; }

static uint64_t scaled(uint64_t v, bool back) { static mach_timebase_info_data_t t; if (!t.denom) mach_timebase_info(&t); return back ? (uint64_t)((__uint128_t)v * t.denom / t.numer) : (uint64_t)((__uint128_t)v * t.numer / t.denom); }
UInt64 AudioGetCurrentHostTime(void) { return mach_absolute_time(); } UInt64 AudioConvertHostTimeToNanos(UInt64 t) { return scaled(t, false); } UInt64 AudioConvertNanosToHostTime(UInt64 t) { return scaled(t, true); } double AudioGetHostClockFrequency(void) { return scaled(1000000000, true); }
OSStatus AudioDeviceDuck(UInt32 d, float level, const void *from, float seconds) { return 0; } // others stay as loud as they are
// The older calls for listeners. The devices of anyOS stay the same while a program runs.
OSStatus AudioDeviceAddPropertyListener(UInt32 d, UInt32 channel, Boolean input, UInt32 what, void *f, void *x) { return 0; } OSStatus AudioDeviceRemovePropertyListener(UInt32 d, UInt32 channel, Boolean input, UInt32 what, void *f) { return 0; }
// The call before AudioDeviceCreateIOProcID. Programs that still know it have the newer one, too.
OSStatus AudioDeviceAddIOProc(UInt32 d, Proc f, void *x) { return 'unop'; } OSStatus AudioDeviceRemoveIOProc(UInt32 d, Proc f) { return 'unop'; }
