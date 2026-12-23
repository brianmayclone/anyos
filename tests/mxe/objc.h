#pragma once
#include <objc/NSObject.h>
#include <objc/runtime.h>
#include <atomic>
extern std::atomic<int> counts[8];  // objects that exist, by kind
struct Rect { double x, y, w, h; };
struct Small { long a, b; };
@protocol NSCopying
- (id)copyWithZone:(NSZone *)zone;
@end
@protocol Named
- (long)number;
@optional
- (void)maybe;
@end
@interface Base : NSObject <Named> {
 @public
  int first;
}
@property(nonatomic) long number;
@property(strong) NSObject *strong;
@property(weak) NSObject *weak;
@property(copy) long (^block)(long);
+ (instancetype)withNumber:(long)n;
- (struct Rect)rect;
- (struct Small)small;
- (long double)wide;
- (double)sum:(int)count, ...;
- (float)add:(float)a to:(double)b many:(int)c :(int)d :(int)e :(int)f :(int)g :(int)h;
@end
@interface Base (More)
- (long)twice;
- (long)replaced;
@end
