// Lists that may hold nil, weak references or plain pointers.
#import "../private.h"
#import "pointers.h"

@implementation NSPointerArray { NSPointerFunctionsOptions _how; void ***_places; NSUInteger _count, _room; }
- (id)initWithOptions:(NSPointerFunctionsOptions)o { if ((self = [super init])) _how = o; return self; }
- (id)init { return [self initWithOptions:NSPointerFunctionsStrongMemory]; }
+ (NSPointerArray *)pointerArrayWithOptions:(NSPointerFunctionsOptions)o { return [[[self alloc] initWithOptions:o] autorelease]; }
+ (NSPointerArray *)strongObjectsPointerArray { return [self pointerArrayWithOptions:NSPointerFunctionsStrongMemory]; }
+ (NSPointerArray *)weakObjectsPointerArray { return [self pointerArrayWithOptions:NSPointerFunctionsWeakMemory]; }
- (void)dealloc { [self setCount:0]; free(_places); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z {
  NSPointerArray *a = [[NSPointerArray alloc] initWithOptions:_how];
  for (NSUInteger i = 0; i < _count; i++) [a addPointer:[self pointerAtIndex:i]];
  return a;
}
- (void)_within:(NSUInteger)i of:(NSUInteger)n { if (i >= n) [NSException raise:NSRangeException format:@"index %lu beyond the %lu of a pointer array", (unsigned long)i, (unsigned long)n]; }
- (NSUInteger)count { return _count; }
- (void)setCount:(NSUInteger)n { while (_count > n) [self removePointerAtIndex:_count - 1]; while (_count < n) [self addPointer:NULL]; }
- (void *)pointerAtIndex:(NSUInteger)i { [self _within:i of:_count]; return pointer_take(_how, _places[i]); }
- (void)addPointer:(void *)p { [self insertPointer:p atIndex:_count]; }
// A weak reference must not move in memory, so each has a place of its own.
- (void)insertPointer:(void *)p atIndex:(NSUInteger)i {
  [self _within:i of:_count + 1];
  if (_count == _room) _places = realloc(_places, (_room = _room * 2 + 8) * sizeof *_places);
  memmove(_places + i + 1, _places + i, (_count - i) * sizeof *_places);
  _places[i] = calloc(1, sizeof(void *)); _count++;
  pointer_put(_how, _places[i], p);
}
- (void)removePointerAtIndex:(NSUInteger)i {
  [self _within:i of:_count];
  void **at = _places[i];
  memmove(_places + i, _places + i + 1, (--_count - i) * sizeof *_places);
  pointer_drop(_how, at); free(at);
}
- (void)replacePointerAtIndex:(NSUInteger)i withPointer:(void *)p { [self _within:i of:_count]; [self insertPointer:p atIndex:i]; [self removePointerAtIndex:i + 1]; }
- (void)compact { for (NSUInteger i = _count; i--;) if (![self pointerAtIndex:i]) [self removePointerAtIndex:i]; }
- (NSArray *)allObjects { NSMutableArray *a = [NSMutableArray array]; for (NSUInteger i = 0; i < _count; i++) { id o = [self pointerAtIndex:i]; if (o) [a addObject:o]; } return a; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)out count:(NSUInteger)most {
  s->itemsPtr = out; s->mutationsPtr = &s->extra[0];
  NSUInteger n = 0;
  while (n < most && s->state < _count) out[n++] = [self pointerAtIndex:s->state++];
  return n;
}
@end
