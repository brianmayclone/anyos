// The beat of the display: 60 calls in a second on a thread of its own.
#import <Foundation/Foundation.h>
#include <mach/mach_time.h>
#include <pthread.h>
typedef struct { int16_t subseconds, subsecondDivisor; uint32_t counter, type, flags; int16_t hours, minutes, seconds, frames; } Smpte;
typedef struct { uint32_t version; int32_t videoTimeScale; int64_t videoTime; uint64_t hostTime; double rateScalar; int64_t videoRefreshPeriod; Smpte smpte; uint64_t flags, reserved; } Stamp;
typedef struct { int64_t value; int32_t scale, flags; } Time;
@interface MXEDisplayLink : NSObject { @public pthread_mutex_t _lock; pthread_cond_t _bell; pthread_t _thread; BOOL _made, _running, _ending; int32_t (*_call)(id, const Stamp *, const Stamp *, uint64_t, uint64_t *, void *); void *_info; int32_t (^_block)(id, const Stamp *, const Stamp *, uint64_t, uint64_t *); }
@end
#define BEAT 16666667ull
static uint64_t nanoseconds(void) { mach_timebase_info_data_t t; mach_timebase_info(&t); return mach_absolute_time() * t.numer / t.denom; }
static Stamp stamp(uint64_t ns, uint64_t n) { mach_timebase_info_data_t t; mach_timebase_info(&t); Stamp s = {0}; s.videoTimeScale = 60000; s.videoTime = (int64_t)n * 1000; s.hostTime = ns * t.denom / t.numer; s.rateScalar = 1; s.videoRefreshPeriod = 1000; s.flags = 0xf; return s; }
static void *beat(void *x) {
  MXEDisplayLink *l = x; pthread_setname_np("CVDisplayLink"); uint64_t next = nanoseconds(), n = 0; pthread_mutex_lock(&l->_lock); while (!l->_ending) {
    if (!l->_running) { pthread_cond_wait(&l->_bell, &l->_lock); next = nanoseconds(); continue; } pthread_mutex_unlock(&l->_lock); uint64_t now = nanoseconds(); next += BEAT; if (next < now) next = now + BEAT; struct timespec w = {0, (long)(next - now)}; if (next > now) nanosleep(&w, NULL);
    @autoreleasepool { Stamp a = stamp(nanoseconds(), n), b = stamp(next + BEAT, ++n); uint64_t out = 0; if (l->_running) { if (l->_block) l->_block(l, &a, &b, 0, &out); else if (l->_call) l->_call(l, &a, &b, 0, &out, l->_info); } } pthread_mutex_lock(&l->_lock); }
  pthread_mutex_unlock(&l->_lock); return NULL;
}
@implementation MXEDisplayLink
- (id)init { if ((self = [super init])) { pthread_mutex_init(&_lock, NULL); pthread_cond_init(&_bell, NULL); } return self; }
- (void)dealloc { [self _run:NO]; if (_made) { pthread_mutex_lock(&_lock); _ending = YES; pthread_cond_signal(&_bell); pthread_mutex_unlock(&_lock); if (pthread_equal(_thread, pthread_self())) { pthread_detach(_thread); return; } pthread_join(_thread, NULL); } [_block release]; pthread_cond_destroy(&_bell); pthread_mutex_destroy(&_lock); [super dealloc]; }
- (void)_run:(BOOL)y { pthread_mutex_lock(&_lock); _running = y; if (y && !_made) _made = !pthread_create(&_thread, NULL, beat, self); pthread_cond_signal(&_bell); pthread_mutex_unlock(&_lock); }
@end
#define L(x) ((MXEDisplayLink *)(x))
enum { WRONG = -6661, RUNS = -6671, STOPPED = -6672 };
int32_t CVDisplayLinkCreateWithCGDisplay(uint32_t d, CFTypeRef *out) { if (!out) return WRONG; *out = (CFTypeRef)[[MXEDisplayLink alloc] init]; return 0; } int32_t CVDisplayLinkCreateWithActiveCGDisplays(CFTypeRef *out) { return CVDisplayLinkCreateWithCGDisplay(1, out); }
int32_t CVDisplayLinkSetCurrentCGDisplay(CFTypeRef l, uint32_t d) { return 0; } uint32_t CVDisplayLinkGetCurrentCGDisplay(CFTypeRef l) { return 1; }
int32_t CVDisplayLinkSetOutputCallback(CFTypeRef l, void *f, void *info) { if (!l) return WRONG; L(l)->_info = info; L(l)->_call = f; return 0; } int32_t CVDisplayLinkSetOutputHandler(CFTypeRef l, id b) { if (!l) return WRONG; id old = L(l)->_block; L(l)->_block = [b copy]; [old release]; return 0; }
int32_t CVDisplayLinkStart(CFTypeRef l) { if (!l) return WRONG; if (L(l)->_running) return RUNS; [L(l) _run:YES]; return 0; } int32_t CVDisplayLinkStop(CFTypeRef l) { if (!l) return WRONG; if (!L(l)->_running) return STOPPED; [L(l) _run:NO]; return 0; } Boolean CVDisplayLinkIsRunning(CFTypeRef l) { return l && L(l)->_running; }
Time CVDisplayLinkGetNominalOutputVideoRefreshPeriod(CFTypeRef l) { return (Time){1000, 60000, 0}; } double CVDisplayLinkGetActualOutputVideoRefreshPeriod(CFTypeRef l) { return 1 / 60.; }
CFTypeRef CVDisplayLinkRetain(CFTypeRef l) { return l ? CFRetain(l) : NULL; } void CVDisplayLinkRelease(CFTypeRef l) { if (l) CFRelease(l); }
uint64_t CVGetCurrentHostTime(void) { return mach_absolute_time(); } double CVGetHostClockFrequency(void) { mach_timebase_info_data_t t; mach_timebase_info(&t); return 1e9 * t.denom / t.numer; }
