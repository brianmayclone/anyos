// Gesture recognizers: clicks and drags with the mouse. The views of anyOS get no gestures of a trackpad.
#import "kit.h"
#import "view.h"
#include <objc/runtime.h>
enum { POSSIBLE, BEGAN, CHANGED, ENDED, CANCELLED, FAILED };
@interface NSGestureRecognizer : NSObject { @protected id _target; SEL _action; NSInteger _state; NSView *_view; id _delegate; BOOL _off; NSPoint _at; }
- (NSInteger)state; - (void)setState:(NSInteger)s; - (void)reset;
@end
@interface NSClickGestureRecognizer : NSGestureRecognizer @end @interface NSPanGestureRecognizer : NSGestureRecognizer @end @interface NSPressGestureRecognizer : NSGestureRecognizer @end @interface NSMagnificationGestureRecognizer : NSGestureRecognizer @end @interface NSRotationGestureRecognizer : NSGestureRecognizer @end
@implementation NSGestureRecognizer
- (id)initWithTarget:(id)t action:(SEL)a { if ((self = [super init])) { _target = t; _action = a; } return self; } - (id)init { return [self initWithTarget:nil action:NULL]; } - (id)initWithCoder:(NSCoder *)c { return [self initWithTarget:nil action:NULL]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (id)target { return _target; } - (void)setTarget:(id)t { _target = t; } - (SEL)action { return _action; } - (void)setAction:(SEL)a { _action = a; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (BOOL)isEnabled { return !_off; } - (void)setEnabled:(BOOL)y { _off = !y; }
- (NSView *)view { return _view; } - (void)_view:(NSView *)v { _view = v; } - (NSInteger)state { return _state; }
- (void)setState:(NSInteger)s { _state = s; if (s >= BEGAN && s <= CANCELLED && _target && _action) [_target performSelector:_action withObject:self]; }
- (void)reset { _state = POSSIBLE; } - (NSPoint)locationInView:(NSView *)v { return v ? [v convertPoint:_at fromView:nil] : _at; }
- (BOOL)delaysPrimaryMouseButtonEvents { return NO; } - (void)setDelaysPrimaryMouseButtonEvents:(BOOL)y { } - (BOOL)delaysSecondaryMouseButtonEvents { return NO; } - (void)setDelaysSecondaryMouseButtonEvents:(BOOL)y { } - (BOOL)delaysMagnificationEvents { return NO; } - (void)setDelaysMagnificationEvents:(BOOL)y { }
- (BOOL)canPreventGestureRecognizer:(id)g { return YES; } - (BOOL)canBePreventedByGestureRecognizer:(id)g { return YES; } - (BOOL)shouldRequireFailureOfGestureRecognizer:(id)g { return NO; } - (BOOL)shouldBeRequiredToFailByGestureRecognizer:(id)g { return NO; }
- (void)mouseDown:(NSEvent *)e { } - (void)mouseDragged:(NSEvent *)e { } - (void)mouseUp:(NSEvent *)e { } - (void)rightMouseDown:(NSEvent *)e { } - (void)rightMouseDragged:(NSEvent *)e { } - (void)rightMouseUp:(NSEvent *)e { } - (void)otherMouseDown:(NSEvent *)e { } - (void)otherMouseDragged:(NSEvent *)e { } - (void)otherMouseUp:(NSEvent *)e { } - (void)magnifyWithEvent:(NSEvent *)e { } - (void)rotateWithEvent:(NSEvent *)e { }
- (void)_see:(NSEvent *)e {
  if (_off) return; NSEventType t = [e type]; _at = [e locationInWindow];
  if ((t == NSEventTypeLeftMouseDown || t == NSEventTypeRightMouseDown) && [_delegate respondsToSelector:@selector(gestureRecognizer:shouldAttemptToRecognizeWithEvent:)] && ![_delegate gestureRecognizer:self shouldAttemptToRecognizeWithEvent:e]) return;
  if (t == NSEventTypeLeftMouseDown) [self mouseDown:e]; else if (t == NSEventTypeLeftMouseDragged) [self mouseDragged:e]; else if (t == NSEventTypeRightMouseDown) [self rightMouseDown:e]; else if (t == NSEventTypeRightMouseDragged) [self rightMouseDragged:e];
  else { if (t == NSEventTypeLeftMouseUp) [self mouseUp:e]; else [self rightMouseUp:e]; if (_state >= ENDED) [self reset]; }
}
- (BOOL)gestureRecognizer:(id)g shouldAttemptToRecognizeWithEvent:(NSEvent *)e { return YES; }
@end
@implementation NSClickGestureRecognizer { NSUInteger _buttons; NSInteger _clicks, _seen; NSPoint _from; BOOL _down; }
- (NSUInteger)buttonMask { return _buttons ? _buttons : 1; } - (void)setButtonMask:(NSUInteger)m { _buttons = m; } - (NSInteger)numberOfClicksRequired { return _clicks ? _clicks : 1; } - (void)setNumberOfClicksRequired:(NSInteger)n { _clicks = n; } - (NSInteger)numberOfTouchesRequired { return 1; } - (void)setNumberOfTouchesRequired:(NSInteger)n { }
- (void)_down:(NSEvent *)e as:(NSUInteger)b { _down = ([self buttonMask] & b) != 0; _seen = [e clickCount]; _from = [e locationInWindow]; }
- (void)_up:(NSEvent *)e { NSPoint p = [e locationInWindow]; if (_down && _seen == [self numberOfClicksRequired] && hypot(p.x - _from.x, p.y - _from.y) < 6) [self setState:ENDED]; _down = NO; }
- (void)mouseDown:(NSEvent *)e { [self _down:e as:1]; } - (void)rightMouseDown:(NSEvent *)e { [self _down:e as:2]; } - (void)mouseUp:(NSEvent *)e { [self _up:e]; } - (void)rightMouseUp:(NSEvent *)e { [self _up:e]; }
@end
@implementation NSPanGestureRecognizer { NSPoint _from, _last; NSTimeInterval _when; NSPoint _speed; NSUInteger _buttons; }
- (NSUInteger)buttonMask { return _buttons ? _buttons : 1; } - (void)setButtonMask:(NSUInteger)m { _buttons = m; } - (NSInteger)numberOfTouchesRequired { return 1; } - (void)setNumberOfTouchesRequired:(NSInteger)n { }
- (NSPoint)translationInView:(NSView *)v { NSPoint a = v ? [v convertPoint:_from fromView:nil] : _from, b = v ? [v convertPoint:_at fromView:nil] : _at; return NSMakePoint(b.x - a.x, b.y - a.y); }
- (void)setTranslation:(NSPoint)p inView:(NSView *)v { NSPoint b = v ? [v convertPoint:_at fromView:nil] : _at, a = NSMakePoint(b.x - p.x, b.y - p.y); _from = v ? [v convertPoint:a toView:nil] : a; } - (NSPoint)velocityInView:(NSView *)v { return _speed; }
- (void)_down:(NSEvent *)e { _from = _last = [e locationInWindow]; _when = [e timestamp]; _speed = NSZeroPoint; }
- (void)_drag:(NSEvent *)e {
  NSTimeInterval d = [e timestamp] - _when; if (d > 0) _speed = NSMakePoint((_at.x - _last.x) / d, (_at.y - _last.y) / d); _last = _at; _when = [e timestamp];
  if (_state != POSSIBLE) { [self setState:CHANGED]; return; } if (hypot(_at.x - _from.x, _at.y - _from.y) < 4) return;
  [self setState:[_delegate respondsToSelector:@selector(gestureRecognizerShouldBegin:)] && !((BOOL (*)(id, SEL, id))objc_msgSend)(_delegate, @selector(gestureRecognizerShouldBegin:), self) ? FAILED : BEGAN];
}
- (void)_up { if (_state == BEGAN || _state == CHANGED) [self setState:ENDED]; }
- (void)mouseDown:(NSEvent *)e { if ([self buttonMask] & 1) [self _down:e]; else _state = FAILED; } - (void)mouseDragged:(NSEvent *)e { if ([self buttonMask] & 1 && _state != FAILED) [self _drag:e]; } - (void)mouseUp:(NSEvent *)e { [self _up]; }
- (void)rightMouseDown:(NSEvent *)e { if ([self buttonMask] & 2) [self _down:e]; else _state = FAILED; } - (void)rightMouseDragged:(NSEvent *)e { if ([self buttonMask] & 2 && _state != FAILED) [self _drag:e]; } - (void)rightMouseUp:(NSEvent *)e { [self _up]; }
@end
@implementation NSPressGestureRecognizer { NSTimeInterval _least; } - (NSTimeInterval)minimumPressDuration { return _least; } - (void)setMinimumPressDuration:(NSTimeInterval)t { _least = t; } @end
@implementation NSMagnificationGestureRecognizer { CGFloat _by; } - (CGFloat)magnification { return _by; } - (void)setMagnification:(CGFloat)v { _by = v; } @end
@implementation NSRotationGestureRecognizer { CGFloat _by; } - (CGFloat)rotation { return _by; } - (void)setRotation:(CGFloat)v { _by = v; } - (CGFloat)rotationInDegrees { return _by * 180 / M_PI; } @end

static char key;
@implementation NSView (NSGestureRecognizer)
- (NSArray *)gestureRecognizers { NSArray *a = objc_getAssociatedObject(self, &key); return a ? a : [NSArray array]; } - (void)setGestureRecognizers:(NSArray *)a { objc_setAssociatedObject(self, &key, a, OBJC_ASSOCIATION_COPY_NONATOMIC); for (NSGestureRecognizer *g in a) [g _view:self]; }
- (void)addGestureRecognizer:(NSGestureRecognizer *)g { if (g) [self setGestureRecognizers:[[self gestureRecognizers] arrayByAddingObject:g]]; }
- (void)removeGestureRecognizer:(NSGestureRecognizer *)g { NSMutableArray *a = [[[self gestureRecognizers] mutableCopy] autorelease]; [a removeObjectIdenticalTo:g]; [self setGestureRecognizers:a]; }
@end
// The recognizers of the view under the pointer and of those around it see the mouse from the press until the release.
@implementation NSWindow (MXEGestures)
- (void)_gestures:(NSEvent *)e {
  static NSArray *now; NSEventType t = [e type]; if (t == NSEventTypeLeftMouseDown || t == NSEventTypeRightMouseDown) { NSMutableArray *a = [NSMutableArray array]; for (NSView *v = [[self contentView] hitTest:[e locationInWindow]]; v; v = [v superview]) if (objc_getAssociatedObject(v, &key)) [a addObjectsFromArray:[v gestureRecognizers]]; [now release]; now = [a retain]; }
  else if (t != NSEventTypeLeftMouseDragged && t != NSEventTypeRightMouseDragged && t != NSEventTypeLeftMouseUp && t != NSEventTypeRightMouseUp) return;
  for (NSGestureRecognizer *g in [[now retain] autorelease]) [g _see:e];
}
@end
