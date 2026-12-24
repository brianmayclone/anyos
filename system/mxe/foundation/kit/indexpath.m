// The way to an entry in nested lists.
#import "../private.h"

@implementation NSIndexPath
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithIndexes:(const NSUInteger [])i length:(NSUInteger)n {
    if ((self = [super init]) && n) { _length = n; _places = malloc(n * sizeof *_places); memcpy(_places, i, n * sizeof *_places); }
    return self;
}
- (id)init { return [self initWithIndexes:NULL length:0]; }
- (id)initWithIndex:(NSUInteger)i { return [self initWithIndexes:&i length:1]; }
+ (id)indexPathWithIndex:(NSUInteger)i { return [[[self alloc] initWithIndex:i] autorelease]; }
+ (id)indexPathWithIndexes:(const NSUInteger [])i length:(NSUInteger)n { return [[[self alloc] initWithIndexes:i length:n] autorelease]; }
- (void)dealloc { free(_places); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSIndexPath *)indexPathByAddingIndex:(NSUInteger)i {
    NSIndexPath *p = [[[NSIndexPath alloc] init] autorelease];
    p->_places = malloc((_length + 1) * sizeof *_places);
    if (_length) memcpy(p->_places, _places, _length * sizeof *_places);
    p->_places[_length] = i; p->_length = _length + 1;
    return p;
}
- (NSIndexPath *)indexPathByRemovingLastIndex { return [NSIndexPath indexPathWithIndexes:_places length:_length ? _length - 1 : 0]; }
- (NSUInteger)indexAtPosition:(NSUInteger)p { return p < _length ? _places[p] : NSNotFound; }
- (NSUInteger)length { return _length; }
- (void)getIndexes:(NSUInteger *)to range:(NSRange)r { CHECK_RANGE(r, _length); if (r.length) memcpy(to, _places + r.location, r.length * sizeof *to); }
- (void)getIndexes:(NSUInteger *)to { [self getIndexes:to range:NSMakeRange(0, _length)]; }
- (NSComparisonResult)compare:(NSIndexPath *)o {
    for (NSUInteger i = 0; i < _length && i < o->_length; i++) if (_places[i] != o->_places[i]) return _places[i] < o->_places[i] ? NSOrderedAscending : NSOrderedDescending;
    return _length == o->_length ? NSOrderedSame : _length < o->_length ? NSOrderedAscending : NSOrderedDescending;
}
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSIndexPath class]] && [self compare:o] == NSOrderedSame); }
- (NSUInteger)hash { NSUInteger h = _length; for (NSUInteger i = 0; i < _length; i++) h = h * 31 + _places[i]; return h; }
- (NSArray *)_numbers { NSMutableArray *a = [NSMutableArray array]; for (NSUInteger i = 0; i < _length; i++) [a addObject:@(_places[i])]; return a; }
- (NSString *)description { return [NSString stringWithFormat:@"<NSIndexPath: %p> {length = %lu, path = %@}", self, (unsigned long)_length, [[self _numbers] componentsJoinedByString:@" - "]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self _numbers] forKey:@"MXEIndexes"]; }
- (id)initWithCoder:(NSCoder *)c {
    NSArray *a = [c decodeObjectForKey:@"MXEIndexes"];
    if (![a isKindOfClass:[NSArray class]]) a = nil;
    if ((self = [self init]) && [a count]) { _places = malloc([a count] * sizeof *_places); for (NSNumber *n in a) _places[_length++] = [n unsignedIntegerValue]; }
    return self;
}
@end
