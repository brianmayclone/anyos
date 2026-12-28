/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSBase.h>
@class NSSortDescriptor;
typedef NS_OPTIONS(NSUInteger, NSBinarySearchingOptions) { NSBinarySearchingFirstEqual = 256, NSBinarySearchingLastEqual = 512, NSBinarySearchingInsertionIndex = 1024 };

@interface NSArray<__covariant Item> : NSObject <NSCopying, NSMutableCopying, NSSecureCoding, NSFastEnumeration>
@property (readonly) NSUInteger count;
- (Item)objectAtIndex:(NSUInteger)i;
- (instancetype)init;
- (instancetype)initWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
@end
@interface NSArray<Item> (NSExtendedArray)
- (NSArray<Item> *)arrayByAddingObject:(Item)o;
- (NSArray<Item> *)arrayByAddingObjectsFromArray:(NSArray<Item> *)a;
- (NSString *)componentsJoinedByString:(NSString *)s;
- (BOOL)containsObject:(Item)o;
- (NSString *)descriptionWithLocale:(id)locale;
- (NSString *)descriptionWithLocale:(id)locale indent:(NSUInteger)level;
- (Item)firstObjectCommonWithArray:(NSArray<Item> *)a;
- (void)getObjects:(Item __unsafe_unretained [])to range:(NSRange)r;
- (void)getObjects:(Item __unsafe_unretained [])to;
- (NSUInteger)indexOfObject:(Item)o;
- (NSUInteger)indexOfObject:(Item)o inRange:(NSRange)r;
- (NSUInteger)indexOfObjectIdenticalTo:(Item)o;
- (NSUInteger)indexOfObjectIdenticalTo:(Item)o inRange:(NSRange)r;
- (BOOL)isEqualToArray:(NSArray<Item> *)a;
@property (readonly) Item firstObject;
@property (readonly) Item lastObject;
- (NSEnumerator<Item> *)objectEnumerator;
- (NSEnumerator<Item> *)reverseObjectEnumerator;
- (NSArray<Item> *)sortedArrayUsingFunction:(NSInteger (*)(Item, Item, void *))f context:(void *)context;
- (NSArray<Item> *)sortedArrayUsingSelector:(SEL)s;
- (NSArray<Item> *)sortedArrayUsingComparator:(NS_NOESCAPE NSComparator)c;
- (NSArray<Item> *)sortedArrayWithOptions:(NSSortOptions)o usingComparator:(NS_NOESCAPE NSComparator)c;
- (NSArray<Item> *)sortedArrayUsingDescriptors:(NSArray<NSSortDescriptor *> *)d;
- (NSArray<Item> *)filteredArrayUsingPredicate:(NSPredicate *)p;
- (NSArray<Item> *)subarrayWithRange:(NSRange)r;
- (void)makeObjectsPerformSelector:(SEL)s;
- (void)makeObjectsPerformSelector:(SEL)s withObject:(id)a;
- (NSArray<Item> *)objectsAtIndexes:(NSIndexSet *)set;
- (Item)objectAtIndexedSubscript:(NSUInteger)i;
- (void)enumerateObjectsUsingBlock:(NS_NOESCAPE void (^)(Item o, NSUInteger i, BOOL *stop))b;
- (void)enumerateObjectsWithOptions:(NSEnumerationOptions)o usingBlock:(NS_NOESCAPE void (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSUInteger)indexOfObjectPassingTest:(NS_NOESCAPE BOOL (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSUInteger)indexOfObjectWithOptions:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSUInteger)indexOfObjectAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSIndexSet *)indexesOfObjectsAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(Item o, NSUInteger i, BOOL *stop))b;
- (void)enumerateObjectsAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o usingBlock:(NS_NOESCAPE void (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSIndexSet *)indexesOfObjectsPassingTest:(NS_NOESCAPE BOOL (^)(Item o, NSUInteger i, BOOL *stop))b;
- (NSUInteger)indexOfObject:(Item)o inSortedRange:(NSRange)r options:(NSBinarySearchingOptions)opts usingComparator:(NS_NOESCAPE NSComparator)c;
- (BOOL)writeToFile:(NSString *)path atomically:(BOOL)atomic;
- (BOOL)writeToURL:(NSURL *)url atomically:(BOOL)atomic;
- (NSArray<NSString *> *)pathsMatchingExtensions:(NSArray<NSString *> *)e;
@end
@interface NSArray<Item> (NSArrayCreation)
+ (instancetype)array;
+ (instancetype)arrayWithObject:(Item)o;
+ (instancetype)arrayWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
+ (instancetype)arrayWithObjects:(Item)first, ... NS_REQUIRES_NIL_TERMINATION;
+ (instancetype)arrayWithArray:(NSArray<Item> *)a;
- (instancetype)initWithObjects:(Item)first, ... NS_REQUIRES_NIL_TERMINATION;
- (instancetype)initWithArray:(NSArray<Item> *)a;
- (instancetype)initWithArray:(NSArray<Item> *)a copyItems:(BOOL)copy;
+ (NSArray<Item> *)arrayWithContentsOfFile:(NSString *)path;
+ (NSArray<Item> *)arrayWithContentsOfURL:(NSURL *)url; + (nullable NSArray<Item> *)arrayWithContentsOfURL:(NSURL *)url error:(NSError **)e;
- (NSArray<Item> *)initWithContentsOfFile:(NSString *)path;
- (NSArray<Item> *)initWithContentsOfURL:(NSURL *)url;
@end
@interface NSMutableArray<Item> : NSArray<Item>
- (void)addObject:(Item)o;
- (void)insertObject:(Item)o atIndex:(NSUInteger)i;
- (void)removeLastObject;
- (void)removeObjectAtIndex:(NSUInteger)i;
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(Item)o;
- (instancetype)initWithCapacity:(NSUInteger)n;
@end
@interface NSMutableArray<Item> (NSExtendedMutableArray)
+ (instancetype)arrayWithCapacity:(NSUInteger)n;
- (void)addObjectsFromArray:(NSArray<Item> *)a;
- (void)exchangeObjectAtIndex:(NSUInteger)a withObjectAtIndex:(NSUInteger)b;
- (void)removeAllObjects;
- (void)removeObject:(Item)o;
- (void)removeObject:(Item)o inRange:(NSRange)r;
- (void)removeObjectIdenticalTo:(Item)o;
- (void)removeObjectIdenticalTo:(Item)o inRange:(NSRange)r;
- (void)removeObjectsInArray:(NSArray<Item> *)a;
- (void)removeObjectsInRange:(NSRange)r;
- (void)removeObjectsAtIndexes:(NSIndexSet *)set;
- (void)replaceObjectsInRange:(NSRange)r withObjectsFromArray:(NSArray<Item> *)a;
- (void)replaceObjectsInRange:(NSRange)r withObjectsFromArray:(NSArray<Item> *)a range:(NSRange)from;
- (void)replaceObjectsAtIndexes:(NSIndexSet *)set withObjects:(NSArray<Item> *)a;
- (void)insertObjects:(NSArray<Item> *)a atIndexes:(NSIndexSet *)set;
- (void)setArray:(NSArray<Item> *)a;
- (void)sortUsingFunction:(NSInteger (*)(Item, Item, void *))f context:(void *)context;
- (void)sortUsingSelector:(SEL)s;
- (void)sortUsingComparator:(NS_NOESCAPE NSComparator)c;
- (void)sortWithOptions:(NSSortOptions)o usingComparator:(NS_NOESCAPE NSComparator)c;
- (void)sortUsingDescriptors:(NSArray<NSSortDescriptor *> *)d;
- (void)filterUsingPredicate:(NSPredicate *)p;
- (void)setObject:(Item)o atIndexedSubscript:(NSUInteger)i;
@end

@interface NSDictionary<__covariant Key, __covariant Item> : NSObject <NSCopying, NSMutableCopying, NSSecureCoding, NSFastEnumeration>
@property (readonly) NSUInteger count;
- (Item)objectForKey:(Key)k;
- (NSEnumerator<Key> *)keyEnumerator;
- (instancetype)init;
- (instancetype)initWithObjects:(const Item __unsafe_unretained [])o forKeys:(const Key<NSCopying> __unsafe_unretained [])k count:(NSUInteger)n;
@end
@interface NSDictionary<Key, Item> (NSExtendedDictionary)
@property (readonly, copy) NSArray<Key> *allKeys;
- (NSArray<Key> *)allKeysForObject:(Item)o;
@property (readonly, copy) NSArray<Item> *allValues;
@property (readonly, copy) NSString *descriptionInStringsFileFormat;
- (NSString *)descriptionWithLocale:(id)locale;
- (NSString *)descriptionWithLocale:(id)locale indent:(NSUInteger)level;
- (BOOL)isEqualToDictionary:(NSDictionary<Key, Item> *)d;
- (NSEnumerator<Item> *)objectEnumerator;
- (NSArray<Item> *)objectsForKeys:(NSArray<Key> *)k notFoundMarker:(Item)m;
- (NSArray<Key> *)keysSortedByValueUsingSelector:(SEL)s;
- (NSArray<Key> *)keysSortedByValueUsingComparator:(NS_NOESCAPE NSComparator)c;
- (void)getObjects:(Item __unsafe_unretained [])o andKeys:(Key __unsafe_unretained [])k;
- (void)getObjects:(Item __unsafe_unretained [])o andKeys:(Key __unsafe_unretained [])k count:(NSUInteger)n;
- (Item)objectForKeyedSubscript:(Key)k;
- (void)enumerateKeysAndObjectsUsingBlock:(NS_NOESCAPE void (^)(Key k, Item o, BOOL *stop))b;
- (void)enumerateKeysAndObjectsWithOptions:(NSEnumerationOptions)o usingBlock:(NS_NOESCAPE void (^)(Key k, Item o, BOOL *stop))b;
- (NSSet<Key> *)keysOfEntriesPassingTest:(NS_NOESCAPE BOOL (^)(Key k, Item o, BOOL *stop))b;
- (BOOL)writeToFile:(NSString *)path atomically:(BOOL)atomic;
- (BOOL)writeToURL:(NSURL *)url atomically:(BOOL)atomic;
@end
@interface NSDictionary<Key, Item> (NSDictionaryCreation)
+ (instancetype)dictionary;
+ (instancetype)dictionaryWithObject:(Item)o forKey:(Key<NSCopying>)k;
+ (instancetype)dictionaryWithObjects:(const Item __unsafe_unretained [])o forKeys:(const Key<NSCopying> __unsafe_unretained [])k count:(NSUInteger)n;
+ (instancetype)dictionaryWithObjectsAndKeys:(id)first, ... NS_REQUIRES_NIL_TERMINATION;
+ (instancetype)dictionaryWithDictionary:(NSDictionary<Key, Item> *)d;
+ (instancetype)dictionaryWithObjects:(NSArray<Item> *)o forKeys:(NSArray<Key<NSCopying>> *)k;
- (instancetype)initWithObjectsAndKeys:(id)first, ... NS_REQUIRES_NIL_TERMINATION;
- (instancetype)initWithDictionary:(NSDictionary<Key, Item> *)d;
- (instancetype)initWithDictionary:(NSDictionary<Key, Item> *)d copyItems:(BOOL)copy;
- (instancetype)initWithObjects:(NSArray<Item> *)o forKeys:(NSArray<Key<NSCopying>> *)k;
+ (NSDictionary<Key, Item> *)dictionaryWithContentsOfFile:(NSString *)path;
+ (NSDictionary<Key, Item> *)dictionaryWithContentsOfURL:(NSURL *)url; + (nullable NSDictionary<Key, Item> *)dictionaryWithContentsOfURL:(NSURL *)url error:(NSError **)e;
- (NSDictionary<Key, Item> *)initWithContentsOfFile:(NSString *)path;
- (NSDictionary<Key, Item> *)initWithContentsOfURL:(NSURL *)url;
+ (id)sharedKeySetForKeys:(NSArray *)k;
@end
@interface NSMutableDictionary<Key, Item> : NSDictionary<Key, Item>
- (void)removeObjectForKey:(Key)k;
- (void)setObject:(Item)o forKey:(Key<NSCopying>)k;
- (instancetype)initWithCapacity:(NSUInteger)n;
@end
@interface NSMutableDictionary<Key, Item> (NSExtendedMutableDictionary)
- (void)addEntriesFromDictionary:(NSDictionary<Key, Item> *)d;
- (void)removeAllObjects;
- (void)removeObjectsForKeys:(NSArray<Key> *)k;
- (void)setDictionary:(NSDictionary<Key, Item> *)d;
- (void)setObject:(Item)o forKeyedSubscript:(Key<NSCopying>)k;
+ (instancetype)dictionaryWithCapacity:(NSUInteger)n;
@end

@interface NSSet<__covariant Item> : NSObject <NSCopying, NSMutableCopying, NSSecureCoding, NSFastEnumeration>
@property (readonly) NSUInteger count;
- (Item)member:(Item)o;
- (NSEnumerator<Item> *)objectEnumerator;
- (instancetype)init;
- (instancetype)initWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
@end
@interface NSSet<Item> (NSExtendedSet)
@property (readonly, copy) NSArray<Item> *allObjects;
- (Item)anyObject;
- (BOOL)containsObject:(Item)o;
- (NSString *)descriptionWithLocale:(id)locale;
- (BOOL)intersectsSet:(NSSet<Item> *)s;
- (BOOL)isEqualToSet:(NSSet<Item> *)s;
- (BOOL)isSubsetOfSet:(NSSet<Item> *)s;
- (void)makeObjectsPerformSelector:(SEL)s;
- (void)makeObjectsPerformSelector:(SEL)s withObject:(id)a;
- (NSSet<Item> *)setByAddingObject:(Item)o;
- (NSSet<Item> *)setByAddingObjectsFromSet:(NSSet<Item> *)s;
- (NSSet<Item> *)setByAddingObjectsFromArray:(NSArray<Item> *)a;
- (void)enumerateObjectsUsingBlock:(NS_NOESCAPE void (^)(Item o, BOOL *stop))b;
- (void)enumerateObjectsWithOptions:(NSEnumerationOptions)o usingBlock:(NS_NOESCAPE void (^)(Item o, BOOL *stop))b;
- (NSSet<Item> *)objectsPassingTest:(NS_NOESCAPE BOOL (^)(Item o, BOOL *stop))b;
- (NSArray<Item> *)sortedArrayUsingDescriptors:(NSArray<NSSortDescriptor *> *)d;
- (NSSet<Item> *)filteredSetUsingPredicate:(NSPredicate *)p;
+ (instancetype)set;
+ (instancetype)setWithObject:(Item)o;
+ (instancetype)setWithObjects:(const Item __unsafe_unretained [])o count:(NSUInteger)n;
+ (instancetype)setWithObjects:(Item)first, ... NS_REQUIRES_NIL_TERMINATION;
+ (instancetype)setWithSet:(NSSet<Item> *)s;
+ (instancetype)setWithArray:(NSArray<Item> *)a;
- (instancetype)initWithObjects:(Item)first, ... NS_REQUIRES_NIL_TERMINATION;
- (instancetype)initWithSet:(NSSet<Item> *)s;
- (instancetype)initWithSet:(NSSet<Item> *)s copyItems:(BOOL)copy;
- (instancetype)initWithArray:(NSArray<Item> *)a;
@end
@interface NSMutableSet<Item> : NSSet<Item>
- (void)addObject:(Item)o;
- (void)removeObject:(Item)o;
- (instancetype)initWithCapacity:(NSUInteger)n;
@end
@interface NSMutableSet<Item> (NSExtendedMutableSet)
- (void)addObjectsFromArray:(NSArray<Item> *)a;
- (void)intersectSet:(NSSet<Item> *)s;
- (void)minusSet:(NSSet<Item> *)s;
- (void)removeAllObjects;
- (void)unionSet:(NSSet<Item> *)s;
- (void)setSet:(NSSet<Item> *)s;
- (void)filterUsingPredicate:(NSPredicate *)p;
+ (instancetype)setWithCapacity:(NSUInteger)n;
@end
@interface NSCountedSet<Item> : NSMutableSet<Item> {
@private
  NSMutableDictionary *_counts;
}
- (NSUInteger)countForObject:(Item)o;
@end
