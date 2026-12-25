// The Multiprocessing Services of Carbon: aligned memory and semaphores.
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
#include <stdlib.h>
#include <sched.h>
#include <unistd.h>
enum { TIMEOUT = -29296, FULL = -29295, BAD = -50, FOREVER = 0x7fffffff, CLEAR = 1 };
unsigned long MPProcessors(void) { return (unsigned long)sysconf(_SC_NPROCESSORS_ONLN); }
unsigned long MPProcessorsScheduled(void) { return MPProcessors(); }
void MPYield(void) { sched_yield(); }
// `align` is the power of two; 0 is the usual one and more than 12 are special pages.
void *MPAllocateAligned(size_t n, UInt8 align, UInt32 options) { void *p = NULL; size_t a = align >= 4 && align <= 12 ? (size_t)1 << align : align > 12 ? 4096 : 16; if (posix_memalign(&p, a, n ? n : 1)) return NULL; if (options & CLEAR) memset(p, 0, n); return p; }
void MPFree(void *p) { free(p); }
void MPBlockCopy(const void *a, void *b, size_t n) { memmove(b, a, n); }
void MPBlockClear(void *p, size_t n) { memset(p, 0, n); }
typedef struct { dispatch_semaphore_t wait; _Atomic long room; } Semaphore;
OSStatus MPCreateSemaphore(unsigned long most, unsigned long now, Semaphore **out) { if (!out || now > most) return BAD; Semaphore *s = calloc(1, sizeof *s); s->wait = dispatch_semaphore_create(0); s->room = (long)(most - now); for (unsigned long i = 0; i < now; i++) dispatch_semaphore_signal(s->wait); *out = s; return 0; }
OSStatus MPDeleteSemaphore(Semaphore *s) { if (!s) return BAD; dispatch_release(s->wait); free(s); return 0; }
OSStatus MPSignalSemaphore(Semaphore *s) { if (!s) return BAD; if (s->room-- <= 0) { s->room++; return FULL; } dispatch_semaphore_signal(s->wait); return 0; }
// The time is in milliseconds, or in microseconds if it is negative.
OSStatus MPWaitOnSemaphore(Semaphore *s, SInt32 time) { if (!s) return BAD; int64_t n = time < 0 ? -(int64_t)time * 1000 : (int64_t)time * 1000000; if (dispatch_semaphore_wait(s->wait, time == FOREVER ? DISPATCH_TIME_FOREVER : dispatch_time(DISPATCH_TIME_NOW, n))) return TIMEOUT; s->room++; return 0; }
