// Parts that work on sound. The only one is the output to the desktop.
#include "sound.h"
#include <dlfcn.h>
typedef struct { UInt32 type, subtype, maker, flags, mask; } Description; typedef struct { Description what; const char *name; } Component;
enum { NO_PART = -3000, INVALID = -10879, BAD_ELEMENT = -10877, BAD_VALUE = -10851, BAD_SCOPE = -10866, NOT_READY = -10867, BAD_FORMAT = -10868, TOO_MANY = -10874, READY = -10849 };
static const Component parts[] = {{{'auou', 'ahal', 'appl', 0, 0}, "Apple: AUHAL"}, {{'auou', 'def ', 'appl', 0, 0}, "Apple: DefaultOutputUnit"}, {{'auou', 'sys ', 'appl', 0, 0}, "Apple: SystemOutputUnit"}};
typedef OSStatus (*Render)(void *, UInt32 *, const Stamp *, UInt32, UInt32, Buffers *); typedef struct { Render call; void *x; } Callback; typedef void (*Changed)(void *, void *, UInt32, UInt32, UInt32);
typedef struct { UInt32 magic; const Component *part; Player player; Callback input, notify[4]; struct { UInt32 what; Changed call; void *x; } watch[8]; UInt32 slice; SInt32 map[MOST_CHANNELS]; UInt32 mapped; bool ready; OSStatus last; } Unit;
static Unit *unit(void *p) { Unit *u = p; return u && u->magic == 'unit' ? u : NULL; }

// A component may come from the copy of these functions in another framework.
void *AudioComponentFindNext(void *c, const Description *d) {
  size_t n = sizeof parts / sizeof *parts, i = 0; if (!d) return NULL; if (c) { while (i < n && parts[i].what.subtype != ((Component *)c)->what.subtype) i++; i++; }
  if (mxe_sound(0, NULL, 0) != RATE) return NULL; for (; i < n; i++) if ((!d->type || d->type == parts[i].what.type) && (!d->subtype || d->subtype == parts[i].what.subtype) && (!d->maker || d->maker == parts[i].what.maker)) return (void *)&parts[i]; return NULL;
}
UInt32 AudioComponentCount(const Description *d) { UInt32 n = 0; for (void *c = NULL; (c = AudioComponentFindNext(c, d)); n++); return n; }
OSStatus AudioComponentCopyName(void *c, CFStringRef *out) { if (!out) return -50; *out = c ? CFStringCreateWithCString(NULL, ((Component *)c)->name, kCFStringEncodingUTF8) : NULL; return c ? 0 : NO_PART; }
OSStatus AudioComponentGetDescription(void *c, Description *d) { if (!c || !d) return NO_PART; *d = ((Component *)c)->what; return 0; } OSStatus AudioComponentGetVersion(void *c, UInt32 *v) { if (!c || !v) return NO_PART; *v = 0x10000; return 0; }
OSStatus AudioComponentInstanceNew(void *c, void **out) {
  if (!out) return -50; *out = NULL; if (!c) return NO_PART; Unit *u = calloc(1, sizeof *u); u->magic = 'unit'; u->part = c; u->slice = SLICE; u->player.format = floats(44100, 2, true); atomic_store(&u->player.volume, 1);
  u->player.pull = Block_copy(^OSStatus(UInt32 *flags, const Stamp *when, UInt32 n, Buffers *b) {
    for (int i = 0; i < 4; i++) if (u->notify[i].call) { UInt32 f = 4; u->notify[i].call(u->notify[i].x, &f, when, 0, n, b); }
    OSStatus e = u->input.call ? u->input.call(u->input.x, flags, when, 0, n, b) : NOT_READY; if (e) u->last = e;
    for (int i = 0; i < 4; i++) if (u->notify[i].call) { UInt32 f = 8 | *flags; u->notify[i].call(u->notify[i].x, &f, when, 0, n, b); } return e; });
  *out = u; return 0;
}
void AudioComponentInstantiate(void *c, UInt32 o, void (^done)(void *, OSStatus)) { done = [[done copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ void *u; OSStatus e = AudioComponentInstanceNew(c, &u); done(u, e); }); }
OSStatus AudioComponentInstanceDispose(void *p) { Unit *u = unit(p); if (!u) return NO_PART; player_stop(&u->player); if (u->player.joined) return 0; Block_release(u->player.pull); u->magic = 0; free(u); return 0; } void *AudioComponentInstanceGetComponent(void *p) { Unit *u = unit(p); return u ? (void *)u->part : NULL; }

static void tell(Unit *u, UInt32 what) { for (int i = 0; i < 8; i++) if (u->watch[i].call && u->watch[i].what == what) u->watch[i].call(u->watch[i].x, u, what, 0, 0); }
OSStatus AudioUnitInitialize(void *p) { Unit *u = unit(p); if (!u) return INVALID; u->ready = true; return 0; } OSStatus AudioUnitUninitialize(void *p) { Unit *u = unit(p); if (!u) return INVALID; player_stop(&u->player); u->ready = false; return 0; }
OSStatus AudioUnitReset(void *p, UInt32 s, UInt32 e) { return unit(p) ? 0 : INVALID; }
typedef struct { UInt32 selector, scope, element; } Address; typedef OSStatus (*Get)(UInt32, const Address *, UInt32, const void *, UInt32 *, void *); typedef OSStatus (*Set)(UInt32, const Address *, UInt32, const void *, UInt32, const void *);
static Address device(UInt32 p) { return (Address){p, 'outp', 0}; }
OSStatus AudioOutputUnitStart(void *p) {
  Unit *u = unit(p); if (!u) return INVALID; if (!u->ready) return NOT_READY; if (atomic_load(&u->player.running)) return 0; u->player.frames = 512; Get get = dlsym(RTLD_DEFAULT, "AudioObjectGetPropertyData"); Address a = device('fsiz'); UInt32 n = 4; if (get) get(2, &a, 0, NULL, &n, &u->player.frames);
  // The size counts frames of the device, the program has its own rate.
  u->player.frames = (UInt32)fmax(16, fmin(ceil(u->player.frames * u->player.format.rate / RATE), fmin(u->slice, SLICE))); OSStatus e = player_start(&u->player); if (!e) tell(u, 2001); return e;
}
OSStatus AudioOutputUnitStop(void *p) { Unit *u = unit(p); if (!u) return INVALID; if (!atomic_load(&u->player.running)) return 0; player_stop(&u->player); tell(u, 2001); return 0; }
OSStatus AudioUnitRender(void *p, UInt32 *f, const Stamp *t, UInt32 b, UInt32 n, Buffers *l) { Unit *u = unit(p); if (!u || !l) return INVALID; if (b) return BAD_ELEMENT; UInt32 none = 0; return u->player.pull(f ? f : &none, t, n, l); }

static OSStatus property(Unit *u, UInt32 p, UInt32 s, UInt32 e, void *out, UInt32 *n, Boolean *writable) {
  _Alignas(8) UInt8 b[256]; UInt32 m = 4, *w = (UInt32 *)b; if (e > 1) return BAD_ELEMENT; bool can = false;
  switch (p) {
    case 8: { Format f = s == 1 && !e ? u->player.format : floats(RATE, 2, true); can = s == 1 && !e; memcpy(b, &f, m = sizeof f); break; } case 2: { Float64 r = s == 1 ? u->player.format.rate : RATE; memcpy(b, &r, m = 8); can = s == 1; break; }
    case 11: *w = 1; break; case 19: w[0] = u->player.format.channels == 1 ? 100 << 16 | 1 : 101 << 16 | 2; w[1] = w[2] = 0; m = 12; can = s == 1; break; case 12: { Float64 r = 0; memcpy(b, &r, m = 8); break; } case 13: ((SInt16 *)b)[0] = -1; ((SInt16 *)b)[1] = 2; break; case 14: *w = u->slice; can = true; break; case 22: *w = (UInt32)u->last; u->last = 0; break; case 23: memcpy(b, &u->input, m = sizeof u->input); can = true; break; case 51: *w = 1; can = true; break;
    case 2000: *w = 2; can = true; break; case 2001: *w = atomic_load(&u->player.running); break; case 2003: *w = e == 0; can = true; break; case 2006: *w = e == 0; break; case 2002: memcpy(b, u->map, m = u->mapped * 4); can = true; break;
    default: { if (p < 0x20000000) return INVALID; Get get = dlsym(RTLD_DEFAULT, "AudioObjectGetPropertyData"); Address a = device(p); m = sizeof b; if (s == 1) a.scope = 'inpt'; OSStatus r = get ? get(2, &a, 0, NULL, &m, b) : INVALID; if (r) return r; } }
  if (writable) *writable = can; if (out) { if (*n < m) return BAD_VALUE; memcpy(out, b, m); } *n = m; return 0;
}
OSStatus AudioUnitGetProperty(void *p, UInt32 i, UInt32 s, UInt32 e, void *out, UInt32 *n) { Unit *u = unit(p); return u && n ? property(u, i, s, e, out, n, NULL) : INVALID; } OSStatus AudioUnitGetPropertyInfo(void *p, UInt32 i, UInt32 s, UInt32 e, UInt32 *n, Boolean *w) { Unit *u = unit(p); UInt32 m = 0; return u ? property(u, i, s, e, NULL, n ? n : &m, w) : INVALID; }
OSStatus AudioUnitSetProperty(void *p, UInt32 i, UInt32 s, UInt32 e, const void *in, UInt32 n) {
  Unit *u = unit(p); if (!u) return INVALID; if (e > 1) return BAD_ELEMENT; UInt32 v = 0; if (in && n >= 4) memcpy(&v, in, 4); bool busy = atomic_load(&u->player.running);
  switch (i) {
    case 8: { Format f; if (!in || n < sizeof f) return BAD_VALUE; memcpy(&f, in, sizeof f); if (s != 1 || e) return e ? BAD_ELEMENT : 0; if (!usable(&f)) return BAD_FORMAT; if (busy) return READY; u->player.format = f; tell(u, 8); return 0; }
    case 2: { Float64 r; if (!in || n < 8) return BAD_VALUE; memcpy(&r, in, 8); if (s != 1) return 0; if (busy) return READY; Format f = u->player.format; f.rate = r; if (!usable(&f)) return BAD_VALUE; u->player.format = f; return 0; }
    case 14: if (!v) return BAD_VALUE; u->slice = v; return 0; case 23: if (n < sizeof u->input) return BAD_VALUE; if (in) memcpy(&u->input, in, sizeof u->input); else u->input = (Callback){0}; return 0;
    // Mono or left and right; more channels are taken in the order in which they come.
    case 19: return in && n < 12 ? BAD_VALUE : 0;
    case 26: case 51: case 2007: return 0; case 2000: return v == 2 || !v ? 0 : BAD_VALUE; case 2003: return e && v ? BAD_VALUE : 0; case 2002: u->mapped = n / 4 > MOST_CHANNELS ? MOST_CHANNELS : n / 4; if (in) memcpy(u->map, in, u->mapped * 4); return 0;
    default: { if (i < 0x20000000) return INVALID; Set set = dlsym(RTLD_DEFAULT, "AudioObjectSetPropertyData"); Address a = device(i); return set ? set(2, &a, 0, NULL, n, in) : INVALID; } }
}
// The volume is the only thing to set.
OSStatus AudioUnitGetParameter(void *p, UInt32 i, UInt32 s, UInt32 e, Float32 *out) { Unit *u = unit(p); if (!u || i != 14 || !out) return -10878; *out = atomic_load(&u->player.volume); return 0; } OSStatus AudioUnitSetParameter(void *p, UInt32 i, UInt32 s, UInt32 e, Float32 v, UInt32 o) { Unit *u = unit(p); if (!u || i != 14 || !isfinite(v)) return -10878; atomic_store(&u->player.volume, fminf(fmaxf(v, 0), 1)); return 0; }
OSStatus AudioUnitAddPropertyListener(void *p, UInt32 i, Changed f, void *x) { Unit *u = unit(p); if (!u || !f) return INVALID; for (int k = 0; k < 8; k++) if (!u->watch[k].call) { u->watch[k].what = i; u->watch[k].x = x; u->watch[k].call = f; return 0; } return INVALID; } OSStatus AudioUnitRemovePropertyListenerWithUserData(void *p, UInt32 i, Changed f, void *x) { Unit *u = unit(p); if (!u) return INVALID; for (int k = 0; k < 8; k++) if (u->watch[k].call == f && u->watch[k].what == i && u->watch[k].x == x) u->watch[k].call = NULL; return 0; }
OSStatus AudioUnitAddRenderNotify(void *p, Render f, void *x) { Unit *u = unit(p); if (!u) return INVALID; for (int k = 0; k < 4; k++) if (!u->notify[k].call) { u->notify[k].x = x; u->notify[k].call = f; return 0; } return INVALID; } OSStatus AudioUnitRemoveRenderNotify(void *p, Render f, void *x) { Unit *u = unit(p); if (!u) return INVALID; for (int k = 0; k < 4; k++) if (u->notify[k].call == f && u->notify[k].x == x) u->notify[k].call = NULL; return 0; }
