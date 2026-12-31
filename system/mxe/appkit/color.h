// The parts of a colour: its components, or the number of a colour of the desktop.
#pragma once
#import "kit.h"
@interface NSColor () { @public CGFloat _v[4]; int _system; CGColorRef _made; int _madeFor; }
+ (void)mxeFillSystemList:(NSColorList *)list;
@end
