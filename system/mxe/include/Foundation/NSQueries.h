/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSFiles.h>
#include <dispatch/dispatch.h>
#include <Foundation/NSString.h>
@class NSRegularExpression;
typedef NS_OPTIONS(uint64_t, NSTextCheckingType) { NSTextCheckingTypeOrthography = 1, NSTextCheckingTypeSpelling = 2, NSTextCheckingTypeDate = 8, NSTextCheckingTypeLink = 32, NSTextCheckingTypeRegularExpression = 1 << 10 };
@interface NSTextCheckingResult : NSObject <NSCopying> { NSRegularExpression *_expression; NSUInteger _count; NSRange *_ranges; }
+ (NSTextCheckingResult *)regularExpressionCheckingResultWithRanges:(NSRange *)r count:(NSUInteger)n regularExpression:(NSRegularExpression *)e;
@property (readonly) NSTextCheckingType resultType;
@property (readonly) NSRange range;
@property (readonly) NSUInteger numberOfRanges;
@property (readonly, copy) NSRegularExpression *regularExpression;
- (NSRange)rangeAtIndex:(NSUInteger)i;
- (NSRange)rangeWithName:(NSString *)n;
- (NSTextCheckingResult *)resultByAdjustingRangesWithOffset:(NSInteger)o;
@end
typedef NS_OPTIONS(NSUInteger, NSRegularExpressionOptions) { NSRegularExpressionCaseInsensitive = 1, NSRegularExpressionAllowCommentsAndWhitespace = 2, NSRegularExpressionIgnoreMetacharacters = 4, NSRegularExpressionDotMatchesLineSeparators = 8, NSRegularExpressionAnchorsMatchLines = 16, NSRegularExpressionUseUnixLineSeparators = 32, NSRegularExpressionUseUnicodeWordBoundaries = 64 };
typedef NS_OPTIONS(NSUInteger, NSMatchingOptions) { NSMatchingReportProgress = 1, NSMatchingReportCompletion = 2, NSMatchingAnchored = 4, NSMatchingWithTransparentBounds = 8, NSMatchingWithoutAnchoringBounds = 16 };
typedef NS_OPTIONS(NSUInteger, NSMatchingFlags) { NSMatchingProgress = 1, NSMatchingCompleted = 2, NSMatchingHitEnd = 4, NSMatchingRequiredEnd = 8, NSMatchingInternalError = 16 };
@interface NSRegularExpression : NSObject <NSCopying, NSSecureCoding> { NSString *_pattern; NSUInteger _options; void *_compiled; }
+ (NSRegularExpression *)regularExpressionWithPattern:(NSString *)p options:(NSRegularExpressionOptions)o error:(NSError **)e;
- (instancetype)initWithPattern:(NSString *)p options:(NSRegularExpressionOptions)o error:(NSError **)e;
@property (readonly, copy) NSString *pattern;
@property (readonly) NSRegularExpressionOptions options;
@property (readonly) NSUInteger numberOfCaptureGroups;
+ (NSString *)escapedPatternForString:(NSString *)s;
+ (NSString *)escapedTemplateForString:(NSString *)s;
- (void)enumerateMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r usingBlock:(void (NS_NOESCAPE ^)(NSTextCheckingResult *m, NSMatchingFlags f, BOOL *stop))b;
- (NSArray<NSTextCheckingResult *> *)matchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r;
- (NSUInteger)numberOfMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r;
- (NSTextCheckingResult *)firstMatchInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r;
- (NSRange)rangeOfFirstMatchInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r;
- (NSString *)stringByReplacingMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r withTemplate:(NSString *)t;
- (NSUInteger)replaceMatchesInString:(NSMutableString *)s options:(NSMatchingOptions)o range:(NSRange)r withTemplate:(NSString *)t;
- (NSString *)replacementStringForResult:(NSTextCheckingResult *)m inString:(NSString *)s offset:(NSInteger)o template:(NSString *)t;
@end

@interface NSPredicate : NSObject <NSCopying, NSSecureCoding>
+ (NSPredicate *)predicateWithFormat:(NSString *)f, ...;
+ (NSPredicate *)predicateWithFormat:(NSString *)f argumentArray:(NSArray *)a;
+ (NSPredicate *)predicateWithFormat:(NSString *)f arguments:(va_list)a;
+ (NSPredicate *)predicateWithValue:(BOOL)v;
+ (NSPredicate *)predicateWithBlock:(BOOL (^)(id o, NSDictionary *variables))b;
@property (readonly, copy) NSString *predicateFormat;
- (instancetype)predicateWithSubstitutionVariables:(NSDictionary *)v;
- (BOOL)evaluateWithObject:(id)o;
- (BOOL)evaluateWithObject:(id)o substitutionVariables:(NSDictionary *)v;
@end
typedef NS_ENUM(NSUInteger, NSCompoundPredicateType) { NSNotPredicateType, NSAndPredicateType, NSOrPredicateType };
@interface NSCompoundPredicate : NSPredicate { NSCompoundPredicateType _type; NSArray *_parts; }
- (instancetype)initWithType:(NSCompoundPredicateType)t subpredicates:(NSArray *)p;
@property (readonly) NSCompoundPredicateType compoundPredicateType;
@property (readonly, copy) NSArray *subpredicates;
+ (NSCompoundPredicate *)andPredicateWithSubpredicates:(NSArray *)p;
+ (NSCompoundPredicate *)orPredicateWithSubpredicates:(NSArray *)p;
+ (NSCompoundPredicate *)notPredicateWithSubpredicate:(NSPredicate *)p;
@end
typedef NS_ENUM(NSUInteger, NSExpressionType) { NSConstantValueExpressionType, NSEvaluatedObjectExpressionType, NSVariableExpressionType, NSKeyPathExpressionType, NSFunctionExpressionType, NSUnionSetExpressionType, NSIntersectSetExpressionType, NSMinusSetExpressionType, NSSubqueryExpressionType = 13, NSAggregateExpressionType, NSAnyKeyExpressionType, NSBlockExpressionType = 19, NSConditionalExpressionType };
@interface NSExpression : NSObject <NSCopying, NSSecureCoding> { NSExpressionType _type; id _value; NSExpression *_operand; NSArray *_arguments; }
+ (NSExpression *)expressionWithFormat:(NSString *)f, ...;
+ (NSExpression *)expressionForConstantValue:(id)v;
+ (NSExpression *)expressionForEvaluatedObject;
+ (NSExpression *)expressionForVariable:(NSString *)n;
+ (NSExpression *)expressionForKeyPath:(NSString *)p;
+ (NSExpression *)expressionForFunction:(NSString *)n arguments:(NSArray *)a;
+ (NSExpression *)expressionForAggregate:(NSArray *)a;
@property (readonly) NSExpressionType expressionType;
@property (readonly, retain) id constantValue;
@property (readonly, copy) NSString *keyPath, *function, *variable;
@property (readonly, copy) NSExpression *operand;
@property (readonly, copy) NSArray *arguments;
- (id)expressionValueWithObject:(id)o context:(NSMutableDictionary *)c;
@end
typedef NS_OPTIONS(NSUInteger, NSComparisonPredicateOptions) { NSCaseInsensitivePredicateOption = 1, NSDiacriticInsensitivePredicateOption = 2, NSNormalizedPredicateOption = 4 };
typedef NS_ENUM(NSUInteger, NSComparisonPredicateModifier) { NSDirectPredicateModifier, NSAllPredicateModifier, NSAnyPredicateModifier };
typedef NS_ENUM(NSUInteger, NSPredicateOperatorType) { NSLessThanPredicateOperatorType, NSLessThanOrEqualToPredicateOperatorType, NSGreaterThanPredicateOperatorType, NSGreaterThanOrEqualToPredicateOperatorType, NSEqualToPredicateOperatorType, NSNotEqualToPredicateOperatorType,
  NSMatchesPredicateOperatorType, NSLikePredicateOperatorType, NSBeginsWithPredicateOperatorType, NSEndsWithPredicateOperatorType, NSInPredicateOperatorType, NSCustomSelectorPredicateOperatorType, NSContainsPredicateOperatorType = 99, NSBetweenPredicateOperatorType };
@interface NSComparisonPredicate : NSPredicate { NSExpression *_left, *_right; NSComparisonPredicateModifier _modifier; NSPredicateOperatorType _type; NSUInteger _options; }
+ (NSComparisonPredicate *)predicateWithLeftExpression:(NSExpression *)l rightExpression:(NSExpression *)r modifier:(NSComparisonPredicateModifier)m type:(NSPredicateOperatorType)t options:(NSComparisonPredicateOptions)o;
- (instancetype)initWithLeftExpression:(NSExpression *)l rightExpression:(NSExpression *)r modifier:(NSComparisonPredicateModifier)m type:(NSPredicateOperatorType)t options:(NSComparisonPredicateOptions)o;
@property (readonly) NSPredicateOperatorType predicateOperatorType;
@property (readonly) NSComparisonPredicateModifier comparisonPredicateModifier;
@property (readonly, retain) NSExpression *leftExpression, *rightExpression;
@property (readonly) NSComparisonPredicateOptions options;
@end

typedef NS_OPTIONS(NSUInteger, NSJSONReadingOptions) { NSJSONReadingMutableContainers = 1, NSJSONReadingMutableLeaves = 2, NSJSONReadingFragmentsAllowed = 4, NSJSONReadingAllowFragments = 4 };
typedef NS_OPTIONS(NSUInteger, NSJSONWritingOptions) { NSJSONWritingPrettyPrinted = 1, NSJSONWritingSortedKeys = 2, NSJSONWritingFragmentsAllowed = 4, NSJSONWritingWithoutEscapingSlashes = 8 };
@interface NSJSONSerialization : NSObject
+ (BOOL)isValidJSONObject:(id)o;
+ (NSData *)dataWithJSONObject:(id)o options:(NSJSONWritingOptions)w error:(NSError **)e;
+ (id)JSONObjectWithData:(NSData *)d options:(NSJSONReadingOptions)r error:(NSError **)e;
@end

typedef NS_ENUM(NSInteger, NSOperationQueuePriority) { NSOperationQueuePriorityVeryLow = -8, NSOperationQueuePriorityLow = -4, NSOperationQueuePriorityNormal = 0, NSOperationQueuePriorityHigh = 4, NSOperationQueuePriorityVeryHigh = 8 };
@interface NSOperation : NSObject { NSMutableArray *_needs; NSCondition *_state; void (^_completion)(void); NSString *_name; NSInteger _priority, _quality; BOOL _running, _done, _cancelled, _told; }
- (void)start;
- (void)main;
- (void)cancel;
@property (readonly, getter=isCancelled) BOOL cancelled;
@property (readonly, getter=isExecuting) BOOL executing;
@property (readonly, getter=isFinished) BOOL finished;
@property (readonly, getter=isConcurrent) BOOL concurrent;
@property (readonly, getter=isAsynchronous) BOOL asynchronous;
@property (readonly, getter=isReady) BOOL ready;
- (void)addDependency:(NSOperation *)o;
- (void)removeDependency:(NSOperation *)o;
@property (readonly, copy) NSArray *dependencies;
@property NSOperationQueuePriority queuePriority;
@property (copy) void (^completionBlock)(void);
- (void)waitUntilFinished;
@property NSQualityOfService qualityOfService;
@property (copy) NSString *name;
@end
@interface NSBlockOperation : NSOperation { NSMutableArray *_blocks; }
+ (instancetype)blockOperationWithBlock:(void (^)(void))b;
- (void)addExecutionBlock:(void (^)(void))b;
@property (readonly, copy) NSArray *executionBlocks;
@end
@interface NSInvocationOperation : NSOperation { NSInvocation *_invocation; }
- (instancetype)initWithTarget:(id)t selector:(SEL)s object:(id)a;
- (instancetype)initWithInvocation:(NSInvocation *)i;
@property (readonly, retain) NSInvocation *invocation;
@property (readonly, retain) id result;
@end
#define NSOperationQueueDefaultMaxConcurrentOperationCount ((NSInteger)-1)
@interface NSOperationQueue : NSObject { NSMutableArray *_all, *_waiting; NSCondition *_state; NSInteger _limit, _quality; NSUInteger _running; NSString *_name; dispatch_queue_t _on; BOOL _suspended, _main; }
@property (class, readonly, retain) NSOperationQueue *currentQueue, *mainQueue;
- (void)addOperation:(NSOperation *)o;
- (void)addOperations:(NSArray *)a waitUntilFinished:(BOOL)w;
- (void)addOperationWithBlock:(void (^)(void))b;
- (void)addBarrierBlock:(void (^)(void))b;
@property NSInteger maxConcurrentOperationCount;
@property (getter=isSuspended) BOOL suspended;
@property (copy) NSString *name;
@property NSQualityOfService qualityOfService;
@property (assign) dispatch_queue_t underlyingQueue;
- (void)cancelAllOperations;
- (void)waitUntilAllOperationsAreFinished;
@property (readonly, copy) NSArray *operations;
@property (readonly) NSUInteger operationCount;
@end
