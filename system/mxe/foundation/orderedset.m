// Sets that keep the order of their objects: an array for the order and a set
// to find out whether an object is there.
#import "private.h"
#import <Foundation/NSOrderedSet.h>

@implementation NSOrderedSet { @protected NSMutableArray *_list; NSMutableSet *_set; }
+ (id)orderedSet { return [[[self alloc] init] autorelease]; }
+ (id)orderedSetWithObject:(id)o { return [[[self alloc] initWithObjects:&o count:1] autorelease]; }
+ (id)orderedSetWithObjects:(const id *)o count:(NSUInteger)n { return [[[self alloc] initWithObjects:o count:n] autorelease]; }
+ (id)orderedSetWithArray:(NSArray *)a { return [[[self alloc] initWithArray:a] autorelease]; }
+ (id)orderedSetWithSet:(NSSet *)s { return [[[self alloc] initWithArray:[s allObjects]] autorelease]; }
+ (id)orderedSetWithOrderedSet:(NSOrderedSet *)s { return [[[self alloc] initWithArray:[s array]] autorelease]; }
+ (id)orderedSetWithObjects:(id)first, ... {
  NSMutableArray *a = [NSMutableArray array]; va_list l; va_start(l, first); for (id o = first; o; o = va_arg(l, id)) [a addObject:o]; va_end(l);
  return [self orderedSetWithArray:a];
}
- (id)init { return [self initWithObjects:NULL count:0]; }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n {
  if ((self = [super init])) { _list = [[NSMutableArray alloc] init]; _set = [[NSMutableSet alloc] init]; for (NSUInteger i = 0; i < n; i++) [self _put:o[i] at:[_list count]]; }
  return self;
}
- (id)initWithObject:(id)o { return [self initWithObjects:&o count:1]; }
- (id)initWithArray:(NSArray *)a { if ((self = [self initWithObjects:NULL count:0])) for (id o in a) [self _put:o at:[_list count]]; return self; }
- (id)initWithSet:(NSSet *)s { return [self initWithArray:[s allObjects]]; }
- (id)initWithOrderedSet:(NSOrderedSet *)s { return [self initWithArray:[s array]]; }
- (void)dealloc { [_list release]; [_set release]; [super dealloc]; }
- (void)_put:(id)o at:(NSUInteger)i { if ([_set containsObject:o]) return; [_list insertObject:o atIndex:i]; [_set addObject:o]; }
- (NSUInteger)count { return [_list count]; }
- (id)objectAtIndex:(NSUInteger)i { return [_list objectAtIndex:i]; }
- (id)objectAtIndexedSubscript:(NSUInteger)i { return [_list objectAtIndex:i]; }
- (NSUInteger)indexOfObject:(id)o { return [_set containsObject:o] ? [_list indexOfObject:o] : NSNotFound; }
- (id)firstObject { return [_list firstObject]; }
- (id)lastObject { return [_list lastObject]; }
- (BOOL)containsObject:(id)o { return [_set containsObject:o]; }
- (NSArray *)array { return [[_list copy] autorelease]; }
- (NSSet *)set { return [[_set copy] autorelease]; }
- (NSArray *)objectsAtIndexes:(NSIndexSet *)i { return [_list objectsAtIndexes:i]; }
- (NSEnumerator *)objectEnumerator { return [_list objectEnumerator]; }
- (NSEnumerator *)reverseObjectEnumerator { return [_list reverseObjectEnumerator]; }
- (NSOrderedSet *)reversedOrderedSet { return [NSOrderedSet orderedSetWithArray:[[_list reverseObjectEnumerator] allObjects]]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id __unsafe_unretained [])b count:(NSUInteger)n { return [_list countByEnumeratingWithState:s objects:b count:n]; }
- (void)enumerateObjectsUsingBlock:(void (^)(id, NSUInteger, BOOL *))b { [_list enumerateObjectsUsingBlock:b]; }
- (NSArray *)sortedArrayUsingComparator:(NSComparator)c { return [_list sortedArrayUsingComparator:c]; }
- (NSArray *)sortedArrayUsingDescriptors:(NSArray *)d { return [_list sortedArrayUsingDescriptors:d]; }
- (BOOL)isEqualToOrderedSet:(NSOrderedSet *)o { return o == self || (o && [_list isEqualToArray:o->_list]); }
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[NSOrderedSet class]] && [self isEqualToOrderedSet:o]; }
- (NSUInteger)hash { return [_list hash]; }
- (BOOL)intersectsSet:(NSSet *)s { return [_set intersectsSet:s]; }
- (BOOL)isSubsetOfSet:(NSSet *)s { return [_set isSubsetOfSet:s]; }
- (BOOL)intersectsOrderedSet:(NSOrderedSet *)s { return [_set intersectsSet:s->_set]; }
- (BOOL)isSubsetOfOrderedSet:(NSOrderedSet *)s { return [_set isSubsetOfSet:s->_set]; }
- (NSString *)description { return [_list description]; }
- (id)copyWithZone:(NSZone *)z { return [self isMemberOfClass:[NSOrderedSet class]] ? [self retain] : [[NSOrderedSet alloc] initWithArray:_list]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableOrderedSet alloc] initWithArray:_list]; }
- (Class)classForCoder { return [self class]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_list forKey:@"NS.objects"]; }
- (id)initWithCoder:(NSCoder *)c { return [self initWithArray:[c decodeObjectForKey:@"NS.objects"]]; }
+ (BOOL)supportsSecureCoding { return YES; }
@end

@implementation NSMutableOrderedSet
+ (id)orderedSetWithCapacity:(NSUInteger)n { return [self orderedSet]; }
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (void)insertObject:(id)o atIndex:(NSUInteger)i { [self _put:o at:i]; }
- (void)removeObjectAtIndex:(NSUInteger)i { [_set removeObject:[_list objectAtIndex:i]]; [_list removeObjectAtIndex:i]; }
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(id)o { NSUInteger there = [self indexOfObject:o]; if (there != NSNotFound && there != i) return; [_set removeObject:[_list objectAtIndex:i]]; [_list replaceObjectAtIndex:i withObject:o]; [_set addObject:o]; }
- (void)setObject:(id)o atIndexedSubscript:(NSUInteger)i { if (i == [_list count]) [self addObject:o]; else [self replaceObjectAtIndex:i withObject:o]; }
- (void)setObject:(id)o atIndex:(NSUInteger)i { [self setObject:o atIndexedSubscript:i]; }
- (void)addObject:(id)o { [self _put:o at:[_list count]]; }
- (void)addObjects:(const id *)o count:(NSUInteger)n { for (NSUInteger i = 0; i < n; i++) [self addObject:o[i]]; }
- (void)addObjectsFromArray:(NSArray *)a { for (id o in [[a copy] autorelease]) [self addObject:o]; }
- (void)removeObject:(id)o { NSUInteger i = [self indexOfObject:o]; if (i != NSNotFound) [self removeObjectAtIndex:i]; }
- (void)removeObjectsInArray:(NSArray *)a { for (id o in [[a copy] autorelease]) [self removeObject:o]; }
- (void)removeObjectsAtIndexes:(NSIndexSet *)i { for (id o in [_list objectsAtIndexes:i]) [_set removeObject:o]; [_list removeObjectsAtIndexes:i]; }
- (void)removeObjectsInRange:(NSRange)r { [self removeObjectsAtIndexes:[NSIndexSet indexSetWithIndexesInRange:r]]; }
- (void)removeAllObjects { [_list removeAllObjects]; [_set removeAllObjects]; }
- (void)exchangeObjectAtIndex:(NSUInteger)a withObjectAtIndex:(NSUInteger)b { [_list exchangeObjectAtIndex:a withObjectAtIndex:b]; }
- (void)moveObjectsAtIndexes:(NSIndexSet *)i toIndex:(NSUInteger)to { NSArray *a = [_list objectsAtIndexes:i]; [self removeObjectsAtIndexes:i]; for (id o in a) [self _put:o at:to++]; }
- (void)_keep:(BOOL)inside of:(NSSet *)s { for (id o in [[_list copy] autorelease]) if ([s containsObject:o] != inside) [self removeObject:o]; }
- (void)intersectSet:(NSSet *)s { [self _keep:YES of:s]; }
- (void)minusSet:(NSSet *)s { [self _keep:NO of:s]; }
- (void)unionSet:(NSSet *)s { [self addObjectsFromArray:[s allObjects]]; }
- (void)intersectOrderedSet:(NSOrderedSet *)s { [self _keep:YES of:[s set]]; }
- (void)minusOrderedSet:(NSOrderedSet *)s { [self _keep:NO of:[s set]]; }
- (void)unionOrderedSet:(NSOrderedSet *)s { [self addObjectsFromArray:[s array]]; }
- (void)sortUsingComparator:(NSComparator)c { [_list sortUsingComparator:c]; }
- (void)sortUsingDescriptors:(NSArray *)d { [_list sortUsingDescriptors:d]; }
@end
