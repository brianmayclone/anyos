// Classes of the Objective-C test. Compiled with ARC like current programs.
#include "objc.h"
#include <cstdarg>
std::atomic<int> counts[8];
@implementation Base { char byte; void *pointer; }
+ (instancetype)withNumber:(long)n { Base *b = [self new]; b.number = n; return b; }
- (instancetype)init { if ((self = [super init])) { counts[0]++; first = 7; } return self; }
- (void)dealloc { counts[0]--; }
- (struct Rect)rect { return {1, 2, 3, (double)_number}; }
- (struct Small)small { return {_number, 5}; }
- (long double)wide { return _number + 0.5L; }
- (double)sum:(int)count, ... { va_list l; va_start(l, count); double s = 0; while (count--) s += va_arg(l, double); va_end(l); return s; }
- (float)add:(float)a to:(double)b many:(int)c :(int)d :(int)e :(int)f :(int)g :(int)h { return a + b + c + d + e + f + g + h; }
- (long)replaced { return 1; }
@end
@implementation Base (More)
- (long)twice { return self.number * 2; }
#pragma clang diagnostic ignored "-Wobjc-protocol-method-implementation"
- (long)replaced { return 2; }
@end
