// Descriptions of animations. They can be made and kept, but views and layers
// change at once.
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <mach/mach_time.h>
#define NAME(k, v) NSString *const k = @v;
NAME(kCAMediaTimingFunctionLinear, "linear") NAME(kCAMediaTimingFunctionEaseIn, "easeIn") NAME(kCAMediaTimingFunctionEaseOut, "easeOut") NAME(kCAMediaTimingFunctionEaseInEaseOut, "easeInEaseOut") NAME(kCAMediaTimingFunctionDefault, "default") NAME(kCAFillModeForwards, "forwards") NAME(kCAFillModeBackwards, "backwards") NAME(kCAFillModeBoth, "both") NAME(kCAFillModeRemoved, "removed") NAME(kCATransitionFade, "fade") NAME(kCATransitionMoveIn, "moveIn") NAME(kCATransitionPush, "push") NAME(kCATransitionReveal, "reveal") NAME(kCATransitionFromRight, "fromRight") NAME(kCATransitionFromLeft, "fromLeft") NAME(kCATransitionFromTop, "fromTop") NAME(kCATransitionFromBottom, "fromBottom")
CFTimeInterval CACurrentMediaTime(void) { mach_timebase_info_data_t t; mach_timebase_info(&t); return (double)mach_absolute_time() * t.numer / t.denom / 1e9; }
@interface CAMediaTimingFunction : NSObject { float _p[4]; }
@end
@implementation CAMediaTimingFunction
+ (id)functionWithName:(NSString *)n { return [n isEqual:kCAMediaTimingFunctionLinear] ? [self functionWithControlPoints:0:0:1:1] : [n isEqual:kCAMediaTimingFunctionEaseIn] ? [self functionWithControlPoints:.42:0:1:1] : [n isEqual:kCAMediaTimingFunctionEaseOut] ? [self functionWithControlPoints:0:0:.58:1] : [n isEqual:kCAMediaTimingFunctionEaseInEaseOut] ? [self functionWithControlPoints:.42:0:.58:1] : [self functionWithControlPoints:.25:.1:.25:1]; }
+ (id)functionWithControlPoints:(float)a :(float)b :(float)c :(float)d { return [[[self alloc] initWithControlPoints:a:b:c:d] autorelease]; } - (id)initWithControlPoints:(float)a :(float)b :(float)c :(float)d { if ((self = [super init])) { _p[0] = a; _p[1] = b; _p[2] = c; _p[3] = d; } return self; }
- (void)getControlPointAtIndex:(size_t)i values:(float *)v { v[0] = i == 0 ? 0 : i == 3 ? 1 : _p[(i - 1) * 2]; v[1] = i == 0 ? 0 : i == 3 ? 1 : _p[(i - 1) * 2 + 1]; }
@end
@interface CAAnimation : NSObject <NSCopying>
@property (retain) CAMediaTimingFunction *timingFunction;
@property (retain) id delegate;
@property (getter=isRemovedOnCompletion) BOOL removedOnCompletion;
@property CFTimeInterval beginTime, duration, timeOffset, repeatDuration;
@property float speed, repeatCount;
@property BOOL autoreverses;
@property (copy) NSString *fillMode;
@end
@interface CAPropertyAnimation : CAAnimation
@property (copy) NSString *keyPath;
@property (getter=isAdditive) BOOL additive;
@property (getter=isCumulative) BOOL cumulative;
@end
@interface CABasicAnimation : CAPropertyAnimation
@property (retain) id fromValue, toValue, byValue;
@end
@interface CAKeyframeAnimation : CAPropertyAnimation
@property (copy) NSArray *values, *keyTimes, *timingFunctions;
@end
@interface CATransition : CAAnimation
@property (copy) NSString *type, *subtype;
@end
@interface CAAnimationGroup : CAAnimation
@property (copy) NSArray *animations;
@end
@implementation CAAnimation
+ (id)animation { return [[[self alloc] init] autorelease]; } - (id)init { if ((self = [super init])) { self.speed = 1; self.removedOnCompletion = YES; } return self; } - (id)copyWithZone:(NSZone *)z { return [self retain]; } - (void)dealloc { [_timingFunction release]; [_delegate release]; [_fillMode release]; [super dealloc]; }
@end
@implementation CAPropertyAnimation
+ (id)animationWithKeyPath:(NSString *)k { CAPropertyAnimation *a = [self animation]; a.keyPath = k; return a; } - (void)dealloc { [_keyPath release]; [super dealloc]; }
@end
@implementation CABasicAnimation
- (void)dealloc { [_fromValue release]; [_toValue release]; [_byValue release]; [super dealloc]; }
@end
@implementation CAKeyframeAnimation
- (void)dealloc { [_values release]; [_keyTimes release]; [_timingFunctions release]; [super dealloc]; }
@end
@implementation CATransition
- (void)dealloc { [_type release]; [_subtype release]; [super dealloc]; }
@end
@implementation CAAnimationGroup
- (void)dealloc { [_animations release]; [super dealloc]; }
@end
NSString *const kCATransactionDisableActions = @"kCATransactionDisableActions", *const kCATransactionAnimationDuration = @"animationDuration", *const kCATransactionAnimationTimingFunction = @"animationTimingFunction", *const kCATransactionCompletionBlock = @"completionBlock";
@interface CATransaction : NSObject
@end
@implementation CATransaction
// Layers change at once. The settings are only kept to be read again.
static _Thread_local BOOL still; static _Thread_local CFTimeInterval duration = .25;
// The same settings by name.
+ (void)setValue:(id)v forKey:(NSString *)k {
  if ([k isEqualToString:kCATransactionDisableActions]) [self setDisableActions:[v boolValue]];
  else if ([k isEqualToString:kCATransactionAnimationDuration]) [self setAnimationDuration:[v doubleValue]];
  else if ([k isEqualToString:kCATransactionAnimationTimingFunction]) [self setAnimationTimingFunction:v];
  else if ([k isEqualToString:kCATransactionCompletionBlock]) [self setCompletionBlock:v];
}
+ (id)valueForKey:(NSString *)k {
  if ([k isEqualToString:kCATransactionDisableActions]) return [NSNumber numberWithBool:[self disableActions]];
  if ([k isEqualToString:kCATransactionAnimationDuration]) return [NSNumber numberWithDouble:[self animationDuration]];
  return nil;
}
static NSRecursiveLock *all(void) { static NSRecursiveLock *l; static dispatch_once_t o; dispatch_once(&o, ^{ l = [[NSRecursiveLock alloc] init]; }); return l; }
// What runs around the next commit, which comes after this turn of the main
// queue: before the layout, before the commit and after it.
enum { PHASES = 3 };
static NSMutableArray *around[PHASES];
static void commit_all(void) {
  for (int i = 0; i < PHASES; i++) {
    NSArray *now; @synchronized([CATransaction class]) { now = around[i]; around[i] = nil; }
    for (void (^f)(void) in now) f();
    [now release];
  }
}
+ (void)addCommitHandler:(void (^)(void))f forPhase:(int)p {
  if (!f || p < 0 || p >= PHASES) return;
  BOOL first = YES; void (^kept)(void) = [f copy];
  @synchronized(self) {
    for (int i = 0; i < PHASES; i++) if (around[i]) first = NO;
    if (!around[p]) around[p] = [[NSMutableArray alloc] init];
    [around[p] addObject:kept];
  }
  [kept release];
  if (first) dispatch_async(dispatch_get_main_queue(), ^{ commit_all(); });
}
+ (void)lock { [all() lock]; } + (void)unlock { [all() unlock]; }
+ (void)begin { } + (void)commit { } + (void)flush { } + (void)setDisableActions:(BOOL)y { still = y; } + (BOOL)disableActions { return still; } + (void)setAnimationDuration:(CFTimeInterval)t { duration = t; } + (CFTimeInterval)animationDuration { return duration; }
+ (void)setAnimationTimingFunction:(CAMediaTimingFunction *)f { } + (CAMediaTimingFunction *)animationTimingFunction { return nil; } + (void)setCompletionBlock:(void (^)(void))b { if (b) dispatch_async(dispatch_get_main_queue(), b); }
@end
