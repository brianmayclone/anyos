/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <Foundation/NSCollections.h>
@class NSIndexSet;
@interface NSOrderedSet<__covariant Item> : NSObject <NSCopying, NSMutableCopying, NSSecureCoding, NSFastEnumeration>
+ (instancetype)orderedSet;
+ (instancetype)orderedSetWithObject:(Item)o;
+ (instancetype)orderedSetWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
+ (instancetype)orderedSetWithArray:(NSArray<Item> *)a;
+ (instancetype)orderedSetWithSet:(NSSet<Item> *)s;
+ (instancetype)orderedSetWithOrderedSet:(NSOrderedSet<Item> *)s;
+ (instancetype)orderedSetWithObjects:(Item)first, ... NS_REQUIRES_NIL_TERMINATION;
- (instancetype)init;
- (instancetype)initWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
- (instancetype)initWithObject:(Item)o;
- (instancetype)initWithArray:(NSArray<Item> *)a;
- (instancetype)initWithSet:(NSSet<Item> *)s;
- (instancetype)initWithOrderedSet:(NSOrderedSet<Item> *)s;
- (NSUInteger)count;
- (Item)objectAtIndex:(NSUInteger)i;
- (Item)objectAtIndexedSubscript:(NSUInteger)i;
- (NSUInteger)indexOfObject:(Item)o;
- (Item)firstObject;
- (Item)lastObject;
- (BOOL)containsObject:(Item)o;
- (NSArray<Item> *)array;
- (NSSet<Item> *)set;
- (NSArray<Item> *)objectsAtIndexes:(NSIndexSet *)i;
- (NSEnumerator<Item> *)objectEnumerator;
- (NSEnumerator<Item> *)reverseObjectEnumerator;
- (NSOrderedSet<Item> *)reversedOrderedSet;
- (void)enumerateObjectsUsingBlock:(void (^)(Item, NSUInteger, BOOL *))b;
- (NSArray<Item> *)sortedArrayUsingComparator:(NSComparator)c;
- (NSArray<Item> *)sortedArrayUsingDescriptors:(NSArray *)d;
- (BOOL)isEqualToOrderedSet:(NSOrderedSet<Item> *)o;
- (BOOL)intersectsSet:(NSSet<Item> *)s;
- (BOOL)isSubsetOfSet:(NSSet<Item> *)s;
- (BOOL)intersectsOrderedSet:(NSOrderedSet<Item> *)s;
- (BOOL)isSubsetOfOrderedSet:(NSOrderedSet<Item> *)s;
@end
@interface NSMutableOrderedSet<Item> : NSOrderedSet<Item>
+ (instancetype)orderedSetWithCapacity:(NSUInteger)n;
- (instancetype)initWithCapacity:(NSUInteger)n;
- (void)insertObject:(Item)o atIndex:(NSUInteger)i;
- (void)removeObjectAtIndex:(NSUInteger)i;
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(Item)o;
- (void)setObject:(Item)o atIndexedSubscript:(NSUInteger)i;
- (void)setObject:(Item)o atIndex:(NSUInteger)i;
- (void)addObject:(Item)o;
- (void)addObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
- (void)addObjectsFromArray:(NSArray<Item> *)a;
- (void)removeObject:(Item)o;
- (void)removeObjectsInArray:(NSArray<Item> *)a;
- (void)removeObjectsAtIndexes:(NSIndexSet *)i;
- (void)removeObjectsInRange:(NSRange)r;
- (void)removeAllObjects;
- (void)exchangeObjectAtIndex:(NSUInteger)a withObjectAtIndex:(NSUInteger)b;
- (void)moveObjectsAtIndexes:(NSIndexSet *)i toIndex:(NSUInteger)to;
- (void)intersectSet:(NSSet<Item> *)s;
- (void)minusSet:(NSSet<Item> *)s;
- (void)unionSet:(NSSet<Item> *)s;
- (void)intersectOrderedSet:(NSOrderedSet<Item> *)s;
- (void)minusOrderedSet:(NSOrderedSet<Item> *)s;
- (void)unionOrderedSet:(NSOrderedSet<Item> *)s;
- (void)sortUsingComparator:(NSComparator)c;
- (void)sortUsingDescriptors:(NSArray *)d;
@end
