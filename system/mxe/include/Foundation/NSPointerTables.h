/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSCollections.h>
typedef NS_OPTIONS(NSUInteger, NSPointerFunctionsOptions) {
    NSPointerFunctionsStrongMemory = 0, NSPointerFunctionsZeroingWeakMemory = 1, NSPointerFunctionsOpaqueMemory = 2,
    NSPointerFunctionsMallocMemory = 3, NSPointerFunctionsMachVirtualMemory = 4, NSPointerFunctionsWeakMemory = 5,
    NSPointerFunctionsObjectPersonality = 0, NSPointerFunctionsOpaquePersonality = 1 << 8,
    NSPointerFunctionsObjectPointerPersonality = 2 << 8, NSPointerFunctionsCStringPersonality = 3 << 8,
    NSPointerFunctionsStructPersonality = 4 << 8, NSPointerFunctionsIntegerPersonality = 5 << 8,
    NSPointerFunctionsCopyIn = 1 << 16
};
typedef NSPointerFunctionsOptions NSMapTableOptions, NSHashTableOptions;
static const NSPointerFunctionsOptions NSMapTableStrongMemory = NSPointerFunctionsStrongMemory, NSMapTableCopyIn = NSPointerFunctionsCopyIn,
    NSMapTableWeakMemory = NSPointerFunctionsWeakMemory, NSMapTableObjectPointerPersonality = NSPointerFunctionsObjectPointerPersonality,
    NSHashTableStrongMemory = NSPointerFunctionsStrongMemory, NSHashTableCopyIn = NSPointerFunctionsCopyIn,
    NSHashTableWeakMemory = NSPointerFunctionsWeakMemory, NSHashTableObjectPointerPersonality = NSPointerFunctionsObjectPointerPersonality;
struct mxe_table;

@interface NSMapTable<Key, Item> : NSObject <NSCopying, NSFastEnumeration> { struct mxe_table *_table; }
- (instancetype)initWithKeyOptions:(NSPointerFunctionsOptions)k valueOptions:(NSPointerFunctionsOptions)v capacity:(NSUInteger)n;
+ (NSMapTable<Key, Item> *)mapTableWithKeyOptions:(NSPointerFunctionsOptions)k valueOptions:(NSPointerFunctionsOptions)v;
+ (NSMapTable<Key, Item> *)strongToStrongObjectsMapTable;
+ (NSMapTable<Key, Item> *)weakToStrongObjectsMapTable;
+ (NSMapTable<Key, Item> *)strongToWeakObjectsMapTable;
+ (NSMapTable<Key, Item> *)weakToWeakObjectsMapTable;
- (Item)objectForKey:(Key)k;
- (void)setObject:(Item)o forKey:(Key)k;
- (void)removeObjectForKey:(Key)k;
- (void)removeAllObjects;
@property (readonly) NSUInteger count;
- (NSEnumerator<Key> *)keyEnumerator;
- (NSEnumerator<Item> *)objectEnumerator;
- (NSDictionary<Key, Item> *)dictionaryRepresentation;
@end

@interface NSHashTable<Item> : NSObject <NSCopying, NSFastEnumeration> { struct mxe_table *_table; }
- (instancetype)initWithOptions:(NSPointerFunctionsOptions)o capacity:(NSUInteger)n;
+ (NSHashTable<Item> *)hashTableWithOptions:(NSPointerFunctionsOptions)o;
+ (NSHashTable<Item> *)weakObjectsHashTable;
- (Item)member:(Item)o;
- (void)addObject:(Item)o;
- (void)removeObject:(Item)o;
- (void)removeAllObjects;
- (BOOL)containsObject:(Item)o;
@property (readonly) NSUInteger count;
@property (readonly) Item anyObject;
@property (readonly, copy) NSArray<Item> *allObjects;
@property (readonly, copy) NSSet<Item> *setRepresentation;
- (NSEnumerator<Item> *)objectEnumerator;
- (void)unionHashTable:(NSHashTable<Item> *)t;
- (void)minusHashTable:(NSHashTable<Item> *)t;
- (void)intersectHashTable:(NSHashTable<Item> *)t;
@end

@interface NSPointerArray : NSObject <NSCopying, NSFastEnumeration>
- (instancetype)initWithOptions:(NSPointerFunctionsOptions)o;
+ (NSPointerArray *)pointerArrayWithOptions:(NSPointerFunctionsOptions)o;
+ (NSPointerArray *)strongObjectsPointerArray;
+ (NSPointerArray *)weakObjectsPointerArray;
@property NSUInteger count;
@property (readonly, copy) NSArray *allObjects;
- (void *)pointerAtIndex:(NSUInteger)i;
- (void)addPointer:(void *)p;
- (void)insertPointer:(void *)p atIndex:(NSUInteger)i;
- (void)removePointerAtIndex:(NSUInteger)i;
- (void)replacePointerAtIndex:(NSUInteger)i withPointer:(void *)p;
- (void)compact;
@end
