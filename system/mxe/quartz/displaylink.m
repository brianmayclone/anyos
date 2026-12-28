// CADisplayLink: calls a method once for each picture of the screen, from a run
// loop. The desktop shows 60 pictures a second.
#import <QuartzCore/QuartzCore.h>

static const CFTimeInterval PICTURE = 1.0 / 60;

@implementation CADisplayLink { id _target; SEL _selector; CFRunLoopTimerRef _timer; CFTimeInterval _now; CAFrameRateRange _range; NSInteger _rate; BOOL _paused, _over; }
static void fire(CFRunLoopTimerRef t, void *link) { [(CADisplayLink *)link _fire]; }
+ (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s {
  CADisplayLink *l = [[self new] autorelease]; l->_target = [t retain]; l->_selector = s;
  return l;
}
- (void)dealloc { [_target release]; if (_timer) CFRelease(_timer); [super dealloc]; }
- (void)_fire {
  if (_paused || _over) return; const CFTimeInterval now = CACurrentMediaTime(), every = [self _every]; if (_now && now - _now < every - PICTURE / 2) return;
  _now = now; [self retain]; [_target performSelector:_selector withObject:self]; [self release];
}
/// Seconds between two calls, whole pictures of the screen.
- (CFTimeInterval)_every { const double wanted = _range.preferred > 0 ? _range.preferred : _range.maximum > 0 ? _range.maximum : _rate; return wanted > 0 && wanted < 60 ? round(60 / wanted) * PICTURE : PICTURE; }
- (void)addToRunLoop:(NSRunLoop *)r forMode:(NSRunLoopMode)m {
  if (_over) return;
  // The timer owns the link, as run loops do on macOS, until `invalidate`.
  if (!_timer) { CFRunLoopTimerContext c = {0, self, CFRetain, CFRelease, NULL}; _timer = CFRunLoopTimerCreate(NULL, CFAbsoluteTimeGetCurrent() + PICTURE, PICTURE, 0, 0, fire, &c); }
  CFRunLoopAddTimer([r getCFRunLoop], _timer, (CFStringRef)m);
}
- (void)removeFromRunLoop:(NSRunLoop *)r forMode:(NSRunLoopMode)m { if (_timer) CFRunLoopRemoveTimer([r getCFRunLoop], _timer, (CFStringRef)m); }
- (void)invalidate { if (_over) return; _over = YES; [[self retain] autorelease]; if (_timer) CFRunLoopTimerInvalidate(_timer); [_target autorelease]; _target = nil; }
- (BOOL)isPaused { return _paused; } - (void)setPaused:(BOOL)y { _paused = y; }
- (CFTimeInterval)timestamp { return _now; } - (CFTimeInterval)duration { return PICTURE; } - (CFTimeInterval)targetTimestamp { return _now + [self _every]; }
- (NSInteger)preferredFramesPerSecond { return _rate; } - (void)setPreferredFramesPerSecond:(NSInteger)n { _rate = n; }
- (CAFrameRateRange)preferredFrameRateRange { return _range; } - (void)setPreferredFrameRateRange:(CAFrameRateRange)r { _range = r; }
@end
