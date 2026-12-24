// Clocks that follow the time of the computer.
#import <Foundation/Foundation.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <time.h>
typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
typedef struct { Time length, shown, decoded; } Timing;
const Timing kCMTimingInfoInvalid = {{0}, {0}, {0}};
extern Time CMTimeMake(int64_t, int32_t), CMTimeMakeWithSeconds(double, int32_t), CMSampleBufferGetDuration(CFTypeRef); extern double CMTimeGetSeconds(Time); extern long CMSampleBufferGetNumSamples(CFTypeRef); extern const Time kCMTimeInvalid;
enum { NANO = 1000000000, NOT_AVAILABLE = -12780 };

@interface MXEClock : NSObject
- (Time)time;
@end
@implementation MXEClock
- (Time)time { return CMTimeMake((int64_t)clock_gettime_nsec_np(CLOCK_UPTIME_RAW), NANO); }
@end
// Runs at a rate of its own from the moment that it was set.
@interface MXETimebase : MXEClock { @public MXEClock *_from; double _rate, _start, _at; pthread_mutex_t _lock; }
@end
@implementation MXETimebase
- (double)now { return _start + (CMTimeGetSeconds([_from time]) - _at) * _rate; } // with the lock
- (Time)time { pthread_mutex_lock(&_lock); double t = [self now]; pthread_mutex_unlock(&_lock); return CMTimeMakeWithSeconds(t, NANO); }
- (void)setRate:(double)r { pthread_mutex_lock(&_lock); _start = [self now]; _at = CMTimeGetSeconds([_from time]); _rate = r; pthread_mutex_unlock(&_lock); }
- (void)setTime:(double)t { pthread_mutex_lock(&_lock); _start = t; _at = CMTimeGetSeconds([_from time]); pthread_mutex_unlock(&_lock); }
- (void)dealloc { [_from release]; pthread_mutex_destroy(&_lock); [super dealloc]; }
@end
CFTypeRef CMClockGetHostTimeClock(void) { static MXEClock *c; static dispatch_once_t once; dispatch_once(&once, ^{ c = [[MXEClock alloc] init]; }); return c; }
Time CMClockGetTime(CFTypeRef c) { return c ? [(MXEClock *)c time] : kCMTimeInvalid; }
OSStatus CMTimebaseCreateWithMasterClock(CFAllocatorRef a, CFTypeRef c, CFTypeRef *out) {
  if (!c || !out) return -50; MXETimebase *t = [[MXETimebase alloc] init]; t->_from = [(id)c retain]; pthread_mutex_init(&t->_lock, NULL); t->_at = CMTimeGetSeconds([t->_from time]); *out = t; return 0;
}
OSStatus CMTimebaseCreateWithSourceClock(CFAllocatorRef a, CFTypeRef c, CFTypeRef *out) { return CMTimebaseCreateWithMasterClock(a, c, out); }
OSStatus CMTimebaseSetRate(CFTypeRef t, double r) { if (!t) return -50; [(MXETimebase *)t setRate:r]; return 0; }
double CMTimebaseGetRate(CFTypeRef t) { return t ? ((MXETimebase *)t)->_rate : 0; }
OSStatus CMTimebaseSetTime(CFTypeRef t, Time v) { if (!t) return -50; [(MXETimebase *)t setTime:CMTimeGetSeconds(v)]; return 0; }
Time CMTimebaseGetTime(CFTypeRef t) { return CMClockGetTime(t); }

// ---- the rest of what programs ask of samples; those here hold plain sound
Time CMSampleBufferGetOutputDuration(CFTypeRef b) { return CMSampleBufferGetDuration(b); }
size_t CMSampleBufferGetTotalSampleSize(CFTypeRef b) { extern const void *CMAudioFormatDescriptionGetStreamBasicDescription(CFTypeRef); const struct { double rate; UInt32 v[8]; } *f = b ? CMAudioFormatDescriptionGetStreamBasicDescription(b) : NULL; return f ? (size_t)CMSampleBufferGetNumSamples(b) * f->v[4] : 0; }
CFTypeRef CMFormatDescriptionGetExtension(CFTypeRef f, CFStringRef k) { return NULL; }
CFDictionaryRef CMCopyDictionaryOfAttachments(CFAllocatorRef a, CFTypeRef of, uint32_t mode) { return NULL; }
OSStatus CMSampleBufferCreateReadyWithImageBuffer(CFAllocatorRef a, CFTypeRef image, CFTypeRef format, const Timing *t, CFTypeRef *out) { if (out) *out = NULL; return NOT_AVAILABLE; }
