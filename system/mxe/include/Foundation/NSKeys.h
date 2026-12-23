/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSProcess.h>
typedef NSString *NSKeyValueOperator, *NSKeyValueChangeKey;
FOUNDATION_EXPORT NSString *const NSTargetObjectUserInfoKey, *const NSUnknownUserInfoKey;
FOUNDATION_EXPORT NSKeyValueOperator const NSAverageKeyValueOperator, NSCountKeyValueOperator, NSDistinctUnionOfArraysKeyValueOperator, NSDistinctUnionOfObjectsKeyValueOperator, NSDistinctUnionOfSetsKeyValueOperator,
    NSMaximumKeyValueOperator, NSMinimumKeyValueOperator, NSSumKeyValueOperator, NSUnionOfArraysKeyValueOperator, NSUnionOfObjectsKeyValueOperator, NSUnionOfSetsKeyValueOperator;
@interface NSObject (NSKeyValueCoding)
@property (class, readonly) BOOL accessInstanceVariablesDirectly;
- (id)valueForKey:(NSString *)k;
- (void)setValue:(id)v forKey:(NSString *)k;
- (BOOL)validateValue:(inout id *)v forKey:(NSString *)k error:(out NSError **)e;
- (NSMutableArray *)mutableArrayValueForKey:(NSString *)k;
- (NSMutableSet *)mutableSetValueForKey:(NSString *)k;
- (id)valueForKeyPath:(NSString *)p;
- (void)setValue:(id)v forKeyPath:(NSString *)p;
- (BOOL)validateValue:(inout id *)v forKeyPath:(NSString *)p error:(out NSError **)e;
- (NSMutableArray *)mutableArrayValueForKeyPath:(NSString *)p;
- (NSMutableSet *)mutableSetValueForKeyPath:(NSString *)p;
- (id)valueForUndefinedKey:(NSString *)k;
- (void)setValue:(id)v forUndefinedKey:(NSString *)k;
- (void)setNilValueForKey:(NSString *)k;
- (NSDictionary *)dictionaryWithValuesForKeys:(NSArray *)keys;
- (void)setValuesForKeysWithDictionary:(NSDictionary *)d;
@end

typedef NS_OPTIONS(NSUInteger, NSKeyValueObservingOptions) { NSKeyValueObservingOptionNew = 1, NSKeyValueObservingOptionOld = 2, NSKeyValueObservingOptionInitial = 4, NSKeyValueObservingOptionPrior = 8 };
typedef NS_ENUM(NSUInteger, NSKeyValueChange) { NSKeyValueChangeSetting = 1, NSKeyValueChangeInsertion, NSKeyValueChangeRemoval, NSKeyValueChangeReplacement };
typedef NS_ENUM(NSUInteger, NSKeyValueSetMutationKind) { NSKeyValueUnionSetMutation = 1, NSKeyValueMinusSetMutation, NSKeyValueIntersectSetMutation, NSKeyValueSetSetMutation };
FOUNDATION_EXPORT NSKeyValueChangeKey const NSKeyValueChangeKindKey, NSKeyValueChangeNewKey, NSKeyValueChangeOldKey, NSKeyValueChangeIndexesKey, NSKeyValueChangeNotificationIsPriorKey;
@interface NSObject (NSKeyValueObserving)
- (void)observeValueForKeyPath:(NSString *)p ofObject:(id)o change:(NSDictionary *)change context:(void *)context;
- (void)addObserver:(NSObject *)o forKeyPath:(NSString *)p options:(NSKeyValueObservingOptions)options context:(void *)context;
- (void)removeObserver:(NSObject *)o forKeyPath:(NSString *)p context:(void *)context;
- (void)removeObserver:(NSObject *)o forKeyPath:(NSString *)p;
- (void)willChangeValueForKey:(NSString *)k;
- (void)didChangeValueForKey:(NSString *)k;
- (void)willChange:(NSKeyValueChange)kind valuesAtIndexes:(NSIndexSet *)i forKey:(NSString *)k;
- (void)didChange:(NSKeyValueChange)kind valuesAtIndexes:(NSIndexSet *)i forKey:(NSString *)k;
- (void)willChangeValueForKey:(NSString *)k withSetMutation:(NSKeyValueSetMutationKind)m usingObjects:(NSSet *)s;
- (void)didChangeValueForKey:(NSString *)k withSetMutation:(NSKeyValueSetMutationKind)m usingObjects:(NSSet *)s;
+ (NSSet *)keyPathsForValuesAffectingValueForKey:(NSString *)k;
+ (BOOL)automaticallyNotifiesObserversForKey:(NSString *)k;
@property void *observationInfo NS_RETURNS_INNER_POINTER;
@end

@interface NSSortDescriptor : NSObject <NSCopying, NSSecureCoding> { NSString *_key; BOOL _ascending; SEL _selector; NSComparator _comparator; }
+ (instancetype)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a;
+ (instancetype)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a selector:(SEL)s;
+ (instancetype)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a comparator:(NSComparator)c;
- (instancetype)initWithKey:(NSString *)k ascending:(BOOL)a;
- (instancetype)initWithKey:(NSString *)k ascending:(BOOL)a selector:(SEL)s;
- (instancetype)initWithKey:(NSString *)k ascending:(BOOL)a comparator:(NSComparator)c;
@property (readonly, copy) NSString *key;
@property (readonly) BOOL ascending;
@property (readonly) SEL selector;
@property (readonly) NSComparator comparator;
@property (readonly, retain) id reversedSortDescriptor;
- (NSComparisonResult)compareObject:(id)a toObject:(id)b;
@end
