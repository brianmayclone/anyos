// The cells of a path control. The control itself is in values.m.
#include "kit.h"

@implementation NSPathCell
- (id)initWithCoder:(NSCoder *)c {
    if (!(self = [super initWithCoder:c])) return nil;
    _pathStyle = [c decodeIntegerForKey:@"NSPathStyle"];
    _allowedTypes = [[c decodeObjectForKey:@"NSAllowedTypes"] copy];
    return self;
}
- (void)dealloc { [_URL release]; [_allowedTypes release]; [_placeholderString release]; [super dealloc]; }
@end

@implementation NSPathComponentCell
- (void)dealloc { [_URL release]; [super dealloc]; }
@end

@implementation NSPathControl (NSCells)
+ (Class)cellClass { return [NSPathCell class]; }
- (void)_adopt:(NSCell *)c {
    [super _adopt:c];
    if (![c isKindOfClass:[NSPathCell class]]) return;
    NSPathCell *p = (NSPathCell *)c;
    [self setPathStyle:p.pathStyle];
    [self setAllowedTypes:p.allowedTypes];
    if (p.placeholderString) [self setPlaceholderString:p.placeholderString];
}
@end
