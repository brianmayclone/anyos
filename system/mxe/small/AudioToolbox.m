// Queues of sound and changing between its formats. Compressed sound is not read yet.
#include "AudioUnit.m"
OSStatus AUEventListenerCreate(void *f, void *x, void *l, void *m, Float32 i, Float32 g, void **out) { if (out) *out = NULL; return NO_PART; } OSStatus AUEventListenerAddEventType(void *l, void *o, const void *e) { return NO_PART; } OSStatus AUListenerDispose(void *l) { return 0; } OSStatus AUParameterListenerNotify(void *l, void *o, const void *p) { return 0; }

// ---- Converter
typedef OSStatus (*Source)(void *, UInt32 *, Buffers *, void **, void *);
typedef struct { UInt32 magic; Format from, to; float *held[MOST_CHANNELS]; UInt32 have, room; double at; SInt32 map[MOST_CHANNELS]; } Converter; // held[0] is the sample before `at` 1
enum { BAD_CONVERSION = 'fmt?', BAD_SIZE = '!siz', NO_PROPERTY = 'prop' };
static void renew(Converter *c) { c->have = 1; c->at = 1; for (UInt32 k = 0; k < MOST_CHANNELS; k++) if (c->held[k]) c->held[k][0] = 0; }
OSStatus AudioConverterNew(const Format *a, const Format *b, Converter **out) {
  if (!a || !b || !out) return -50; *out = NULL; if (!usable(a) || !usable(b)) return BAD_CONVERSION; Converter *c = calloc(1, sizeof *c); c->magic = 'conv'; c->from = *a; c->to = *b; c->room = 2 * SLICE; for (UInt32 k = 0; k < a->channels; k++) c->held[k] = calloc(c->room, 4);
  for (UInt32 k = 0; k < MOST_CHANNELS; k++) c->map[k] = a->channels == 1 ? 0 : k < a->channels ? (SInt32)k : -1; renew(c); *out = c; return 0;
}
OSStatus AudioConverterDispose(Converter *c) { if (!c || c->magic != 'conv') return -50; for (UInt32 k = 0; k < MOST_CHANNELS; k++) free(c->held[k]); c->magic = 0; free(c); return 0; } OSStatus AudioConverterReset(Converter *c) { if (!c || c->magic != 'conv') return -50; renew(c); return 0; }
OSStatus AudioConverterSetProperty(Converter *c, UInt32 p, UInt32 n, const void *v) { if (!c || !v) return -50; switch (p) { case 'chmp': if (n > sizeof c->map) return BAD_SIZE; memcpy(c->map, v, n); return 0; case 'srcq': case 'srca': case 'prmm': case 'cdqu': return 0; } return NO_PROPERTY; }
OSStatus AudioConverterGetProperty(Converter *c, UInt32 p, UInt32 *n, void *v) { if (!c || !n || !v) return -50; UInt32 w; switch (p) { case 'acfd': case 'acod': if (*n < sizeof(Format)) return BAD_SIZE; memcpy(v, p == 'acfd' ? &c->from : &c->to, *n = sizeof(Format)); return 0; case 'xops': case 'mops': w = c->to.packet_bytes; break; case 'mips': case 'xips': w = c->from.packet_bytes; break;
    case 'cobs': if (*n < 4) return BAD_SIZE; memcpy(&w, v, 4); w = (UInt32)(w / c->from.frame_bytes * c->to.rate / c->from.rate) * c->to.frame_bytes; break; case 'cibs': if (*n < 4) return BAD_SIZE; memcpy(&w, v, 4); w = (UInt32)ceil(w / c->to.frame_bytes * c->from.rate / c->to.rate) * c->from.frame_bytes; break; default: return NO_PROPERTY; } if (*n < 4) return BAD_SIZE; memcpy(v, &w, *n = 4); return 0; }
OSStatus AudioConverterGetPropertyInfo(Converter *c, UInt32 p, UInt32 *n, Boolean *writable) {
  if (!c || c->magic != 'conv') return -50; UInt32 size;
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
  if (!c || c->magic != 'conv' || !f || !n || !b) return -50; UInt32 want = MIN(*n, holds(&c->to, b)), done = 0; OSStatus e = 0; UInt32 count = c->from.flags & SEPARATE ? c->from.channels : 1; Buffers *in = calloc(1, sizeof(Buffers) + count * sizeof(Buffer));
  while ((done += give(c, b, done, want - done)) < want) {
    UInt32 need = (UInt32)fmin(ceil((want - done) * c->from.rate / c->to.rate) + 1, c->room - c->have); if (c->from.rate == c->to.rate) need = MIN(want - done, c->room - c->have); in->count = count; for (UInt32 i = 0; i < count; i++) in->buffers[i] = (Buffer){c->from.flags & SEPARATE ? 1 : c->from.channels, need * c->from.frame_bytes, NULL};
    UInt32 got = need; e = f(c, &got, in, NULL, x); got = MIN(got, holds(&c->from, in)); if (!got) break; for (UInt32 k = 0; k < got;) { UInt32 m = MIN(got - k, c->room - c->have); if (!m) { done += give(c, b, done, want - done); m = MIN(got - k, c->room - c->have); if (!m) break; } take(c, in, k, m); k += m; } if (e) { done += give(c, b, done, want - done); break; } }
  free(in); *n = done; filled(&c->to, b, done); return e;
}
OSStatus AudioConverterConvertComplexBuffer(Converter *c, UInt32 n, const Buffers *in, Buffers *out) { if (!c || c->magic != 'conv' || !in || !out) return -50; if (c->from.rate != c->to.rate) return 'op??'; if (holds(&c->from, in) < n || holds(&c->to, out) < n) return BAD_SIZE; for (UInt32 k = 0; k < n;) { UInt32 m = MIN(n - k, SLICE); take(c, in, k, m); give(c, out, k, m); k += m; } filled(&c->to, out, n); return 0; }
OSStatus AudioConverterConvertBuffer(Converter *c, UInt32 n, const void *in, UInt32 *m, void *out) { if (!c || c->magic != 'conv' || !m) return -50; if ((c->from.flags | c->to.flags) & SEPARATE && (c->from.channels > 1 || c->to.channels > 1)) return 'op??'; Buffers a = {1, {{c->from.channels, n, (void *)in}}}, b = {1, {{c->to.channels, *m, out}}}; OSStatus e = AudioConverterConvertComplexBuffer(c, n / c->from.frame_bytes, &a, &b); *m = e ? 0 : b.buffers[0].bytes; return e; }

// ---- Queues
typedef struct { const UInt32 room; void *const data; UInt32 bytes; void *x; const UInt32 packets_room; void *const packets; UInt32 packet_count; } Piece; typedef struct Queue Queue; typedef void (*Used)(void *, Queue *, Piece *); typedef void (*QueueChanged)(void *, Queue *, UInt32);
struct Queue { UInt32 magic; Format format; Player player; pthread_mutex_t lock; NSMutableArray *waiting; UInt32 used; Used call; void *x; CFRunLoopRef loop; CFStringRef mode; void (^block)(Queue *, Piece *); dispatch_queue_t on; QueueChanged changed; void *cx; bool ending; UInt64 played; bool records; Recorder listener; Stamp begun; };
typedef void (*Filled)(void *, Queue *, Piece *, const Stamp *, UInt32, const void *);
enum { BAD_QUEUE = -66681, BAD_PROPERTY = -66684, BAD_PARAMETER = -66683, BAD_BUFFER = -66687, RUNNING = 'aqrn' };
static Queue *queue(Queue *q) { return q && q->magic == 'aqou' ? q : NULL; }
static void returned(Queue *q, Piece *p) {
  if (q->block) { void (^b)(Queue *, Piece *) = q->block; if (q->on) dispatch_async(q->on, ^{ b(q, p); }); else b(q, p); return; } if (!q->call) return; if (!q->loop) { q->call(q->x, q, p); return; }
  CFRunLoopPerformBlock(q->loop, q->mode ? q->mode : kCFRunLoopCommonModes, ^{ q->call(q->x, q, p); }); CFRunLoopWakeUp(q->loop);
}
static void turned(Queue *q) { if (q->changed) q->changed(q->cx, q, RUNNING); }
static OSStatus pull(Queue *q, UInt32 *flags, UInt32 n, Buffers *b) {
  UInt32 size = q->format.frame_bytes, done = 0;
  while (done < n) {
    pthread_mutex_lock(&q->lock); if (![q->waiting count]) { bool end = q->ending; pthread_mutex_unlock(&q->lock); if (end && !done) { q->ending = false; atomic_store(&q->player.running, false); turned(q); } break; }
    Piece *p = [[q->waiting objectAtIndex:0] pointerValue]; UInt32 left = p->bytes > q->used ? (p->bytes - q->used) / size : 0, m = MIN(left, n - done); if (m) memcpy((UInt8 *)b->buffers[0].data + done * size, (UInt8 *)p->data + q->used, m * size); done += m; q->used += m * size; bool out = m == left; if (out) { [q->waiting removeObjectAtIndex:0]; q->used = 0; } pthread_mutex_unlock(&q->lock); if (out) returned(q, p);
  } q->played += done; return 0;
}
// A piece goes back when it is full, or when the recording ends.
static void full(Queue *q, Piece *p, Stamp when) {
  Filled f = (Filled)(void *)q->call; UInt32 n = p->bytes / q->format.frame_bytes; if (!f) return; if (!q->loop) { f(q->x, q, p, &when, n, NULL); return; }
  CFRunLoopPerformBlock(q->loop, q->mode ? q->mode : kCFRunLoopCommonModes, ^{ if (q->call) f(q->x, q, p, &when, n, NULL); }); CFRunLoopWakeUp(q->loop);
}
static void hear(Queue *q, const Stamp *when, UInt32 n, float *const side[2]) {
  UInt32 size = q->format.frame_bytes; q->played += n;
  for (UInt32 done = 0; done < n;) {
    pthread_mutex_lock(&q->lock); if (![q->waiting count]) { pthread_mutex_unlock(&q->lock); return; } Piece *p = [[q->waiting objectAtIndex:0] pointerValue]; UInt32 room = p->room / size; if (!q->used) { q->begun = *when; q->begun.sample += done; }
    UInt32 m = MIN(n - done, room - q->used); Buffers b = {1, {{q->format.channels, m * size, (UInt8 *)p->data + q->used * size}}}; float *part[2] = {side[0] + done, side[1] + done}; heard(&q->format, &b, 0, m, part); q->used += m; done += m; p->bytes = q->used * size;
    bool out = q->used >= room; Stamp begun = q->begun; if (out) { [q->waiting removeObjectAtIndex:0]; q->used = 0; } pthread_mutex_unlock(&q->lock); if (out) full(q, p, begun);
  }
}
static OSStatus queue_new(const Format *f, Queue **out) { if (!f || !out) return -50; *out = NULL; if (!usable(f) || (f->flags & SEPARATE && f->channels > 1)) return BAD_CONVERSION; if (mxe_sound(0, NULL, 0) != RATE) return -66680; Queue *q = calloc(1, sizeof *q); q->magic = 'aqou'; q->format = q->player.format = *f; q->player.frames = 512; atomic_store(&q->player.volume, 1); pthread_mutex_init(&q->lock, NULL); q->waiting = [[NSMutableArray alloc] init]; q->player.pull = Block_copy(^OSStatus(UInt32 *flags, const Stamp *when, UInt32 n, Buffers *b) { return pull(q, flags, n, b); }); *out = q; return 0; }
OSStatus AudioQueueNewOutput(const Format *f, Used call, void *x, CFRunLoopRef loop, CFStringRef mode, UInt32 flags, Queue **out) { OSStatus e = queue_new(f, out); if (e) return e; Queue *q = *out; q->call = call; q->x = x; if (loop) q->loop = (CFRunLoopRef)CFRetain(loop); if (mode) q->mode = CFRetain(mode); return 0; }
OSStatus AudioQueueNewOutputWithDispatchQueue(Queue **out, const Format *f, UInt32 flags, dispatch_queue_t on, void (^block)(Queue *, Piece *)) { OSStatus e = queue_new(f, out); if (e) return e; (*out)->block = Block_copy(block); if (on) dispatch_retain((*out)->on = on); return 0; }
OSStatus AudioQueueNewInput(const Format *f, void *call, void *x, CFRunLoopRef loop, CFStringRef mode, UInt32 flags, Queue **out) {
  if (!f || !out) return -50; *out = NULL; if (!usable(f) || (f->flags & SEPARATE && f->channels > 1)) return BAD_CONVERSION; if (!microphone()) return -66680; Queue *q = calloc(1, sizeof *q); q->magic = 'aqou'; q->records = true; q->format = *f; q->call = (Used)call; q->x = x; pthread_mutex_init(&q->lock, NULL); q->waiting = [[NSMutableArray alloc] init];
  if (loop) q->loop = (CFRunLoopRef)CFRetain(loop); if (mode) q->mode = CFRetain(mode); q->listener.rate = f->rate; q->listener.frames = 512; q->listener.hear = Block_copy(^OSStatus(const Stamp *when, UInt32 n, float *const side[2]) { hear(q, when, n, side); return 0; }); *out = q; return 0;
}
static bool goes(Queue *q) { return atomic_load(q->records ? &q->listener.running : &q->player.running); }
static void halt(Queue *q) { if (q->records) listener_stop(&q->listener); else player_stop(&q->player); }
OSStatus AudioQueueAllocateBuffer(Queue *q, UInt32 n, Piece **out) { if (!queue(q) || !out) return BAD_QUEUE; Piece *p = calloc(1, sizeof *p + 16 + n); Piece v = {n, (UInt8 *)p + sizeof *p + 8, 0, NULL, 0, NULL, 0}; memcpy(p, &v, sizeof v); *out = p; return 0; } OSStatus AudioQueueAllocateBufferWithPacketDescriptions(Queue *q, UInt32 n, UInt32 d, Piece **out) { return AudioQueueAllocateBuffer(q, n, out); }
OSStatus AudioQueueFreeBuffer(Queue *q, Piece *p) { if (!queue(q)) return BAD_QUEUE; pthread_mutex_lock(&q->lock); bool busy = [q->waiting containsObject:[NSValue valueWithPointer:p]]; pthread_mutex_unlock(&q->lock); if (busy) return -66679; free(p); return 0; }
OSStatus AudioQueueEnqueueBuffer(Queue *q, Piece *p, UInt32 n, const void *d) { if (!queue(q)) return BAD_QUEUE; if (!p || (!q->records && p->bytes > p->room) || (q->records && p->room < q->format.frame_bytes)) return BAD_BUFFER; pthread_mutex_lock(&q->lock); [q->waiting addObject:[NSValue valueWithPointer:p]]; pthread_mutex_unlock(&q->lock); return 0; }
OSStatus AudioQueueEnqueueBufferWithParameters(Queue *q, Piece *p, UInt32 n, const void *d, UInt32 a, UInt32 z, UInt32 k, const void *v, const Stamp *t, Stamp *w) { return AudioQueueEnqueueBuffer(q, p, n, d); } OSStatus AudioQueuePrime(Queue *q, UInt32 n, UInt32 *m) { if (m) *m = n; return queue(q) ? 0 : BAD_QUEUE; }
OSStatus AudioQueueStart(Queue *q, const Stamp *t) { if (!queue(q)) return BAD_QUEUE; if (goes(q)) return 0; q->ending = false; OSStatus e = q->records ? listener_start(&q->listener) : player_start(&q->player); if (!e) turned(q); return e; } OSStatus AudioQueuePause(Queue *q) { if (!queue(q)) return BAD_QUEUE; halt(q); return 0; }
static void drop(Queue *q) { for (;;) { pthread_mutex_lock(&q->lock); Piece *p = [q->waiting count] ? [[q->waiting objectAtIndex:0] pointerValue] : NULL; if (p) [q->waiting removeObjectAtIndex:0]; if (p && q->records) p->bytes = q->used * q->format.frame_bytes; q->used = 0; pthread_mutex_unlock(&q->lock); if (!p) break; if (q->records) full(q, p, q->begun); else returned(q, p); } }
OSStatus AudioQueueFlush(Queue *q) { return queue(q) ? 0 : BAD_QUEUE; } OSStatus AudioQueueReset(Queue *q) { if (!queue(q)) return BAD_QUEUE; drop(q); return 0; } OSStatus AudioQueueStop(Queue *q, Boolean now) { if (!queue(q)) return BAD_QUEUE; if (!now && !q->records && goes(q)) { q->ending = true; return 0; } bool ran = goes(q); halt(q); drop(q); if (ran) turned(q); return 0; }
OSStatus AudioQueueDispose(Queue *q, Boolean now) { if (!queue(q)) return BAD_QUEUE; q->call = NULL; q->changed = NULL; if (q->block) q->block = NULL; halt(q); pthread_mutex_lock(&q->lock); [q->waiting removeAllObjects]; pthread_mutex_unlock(&q->lock); q->magic = 0; if (!q->player.joined && !q->listener.joined) { Block_release(q->records ? (void *)q->listener.hear : (void *)q->player.pull); [q->waiting release]; } return 0; }
OSStatus AudioQueueSetParameter(Queue *q, UInt32 p, Float32 v) { if (!queue(q)) return BAD_QUEUE; if (p == 1) atomic_store(&q->player.volume, isfinite(v) ? fminf(fmaxf(v, 0), 1) : 0); return p == 1 || p == 4 || p == 13 ? 0 : BAD_PARAMETER; } OSStatus AudioQueueGetParameter(Queue *q, UInt32 p, Float32 *v) { if (!queue(q)) return BAD_QUEUE; if (p != 1 || !v) return BAD_PARAMETER; *v = atomic_load(&q->player.volume); return 0; }
OSStatus AudioQueueGetProperty(Queue *q, UInt32 p, void *v, UInt32 *n) { if (!queue(q)) return BAD_QUEUE; if (p != RUNNING || !v || !n || *n < 4) return BAD_PROPERTY; UInt32 y = goes(q); memcpy(v, &y, *n = 4); return 0; } OSStatus AudioQueueGetPropertySize(Queue *q, UInt32 p, UInt32 *n) { if (p != RUNNING || !n) return BAD_PROPERTY; *n = 4; return 0; } OSStatus AudioQueueSetProperty(Queue *q, UInt32 p, const void *v, UInt32 n) { return queue(q) ? (p == 'aqcd' || p == 'q_tp' ? 0 : BAD_PROPERTY) : BAD_QUEUE; }
OSStatus AudioQueueAddPropertyListener(Queue *q, UInt32 p, QueueChanged f, void *x) { if (!queue(q)) return BAD_QUEUE; if (p != RUNNING) return BAD_PROPERTY; q->cx = x; q->changed = f; return 0; } OSStatus AudioQueueRemovePropertyListener(Queue *q, UInt32 p, QueueChanged f, void *x) { if (!queue(q)) return BAD_QUEUE; q->changed = NULL; return 0; }
OSStatus AudioQueueGetCurrentTime(Queue *q, void *line, Stamp *t, Boolean *gap) { if (!queue(q)) return BAD_QUEUE; if (gap) *gap = false; if (!t) return 0; int late = q->records ? 0 : mxe_sound(2, NULL, 0); double at = q->played - (late > 0 ? late * q->format.rate / RATE : 0); *t = (Stamp){fmax(at, 0), mach_absolute_time(), 1, 0, {0}, 7, 0}; return 0; }
// What could be asked about formats is not known.
OSStatus AudioFormatGetPropertyInfo(UInt32 k, UInt32 n, const void *s, UInt32 *size) { if (size) *size = 0; return 'prop'; } OSStatus AudioFormatGetProperty(UInt32 k, UInt32 n, const void *s, UInt32 *size, void *out) { if (size) *size = 0; return 'prop'; }
