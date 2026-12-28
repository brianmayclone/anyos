/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSBase.h>
@class NSTimeZone, NSTimer, NSRunLoop;

@interface NSURL : NSObject <NSCopying, NSSecureCoding>
- (instancetype)initWithString:(NSString *)s;
- (instancetype)initWithString:(NSString *)s relativeToURL:(NSURL *)base;
+ (instancetype)URLWithString:(NSString *)s;
+ (instancetype)URLWithString:(NSString *)s relativeToURL:(NSURL *)base;
- (instancetype)initFileURLWithPath:(NSString *)p;
- (instancetype)initFileURLWithPath:(NSString *)p isDirectory:(BOOL)d;
- (instancetype)initFileURLWithPath:(NSString *)p relativeToURL:(NSURL *)base;
- (instancetype)initFileURLWithPath:(NSString *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)base;
- (instancetype)initFileURLWithFileSystemRepresentation:(const char *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)base;
+ (NSURL *)fileURLWithPath:(NSString *)p;
+ (NSURL *)fileURLWithPath:(NSString *)p isDirectory:(BOOL)d;
+ (NSURL *)fileURLWithPath:(NSString *)p relativeToURL:(NSURL *)base;
+ (NSURL *)fileURLWithPath:(NSString *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)base;
+ (NSURL *)fileURLWithFileSystemRepresentation:(const char *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)base;
+ (NSURL *)fileURLWithPathComponents:(NSArray *)c;
@property (readonly, copy) NSString *absoluteString, *relativeString, *resourceSpecifier, *scheme, *host, *user, *password, *path, *fragment, *query, *relativePath;
@property (readonly, copy) NSURL *baseURL, *absoluteURL, *standardizedURL, *filePathURL, *fileReferenceURL;
@property (readonly, copy) NSNumber *port;
@property (readonly, getter=isFileURL) BOOL fileURL;
@property (readonly) BOOL hasDirectoryPath;
@property (readonly) const char *fileSystemRepresentation NS_RETURNS_INNER_POINTER;
- (BOOL)getFileSystemRepresentation:(char *)to maxLength:(NSUInteger)n;
- (BOOL)isFileReferenceURL;
- (BOOL)checkResourceIsReachableAndReturnError:(NSError **)e;
@property (readonly, copy) NSArray *pathComponents;
@property (readonly, copy) NSString *lastPathComponent, *pathExtension;
- (NSURL *)URLByAppendingPathComponent:(NSString *)c;
- (NSURL *)URLByAppendingPathComponent:(NSString *)c isDirectory:(BOOL)d;
- (NSURL *)URLByAppendingPathExtension:(NSString *)e;
@property (readonly, copy) NSURL *URLByDeletingLastPathComponent, *URLByDeletingPathExtension, *URLByStandardizingPath, *URLByResolvingSymlinksInPath;
+ (nullable NSURL *)URLByResolvingAliasFileAtURL:(NSURL *)u options:(NSUInteger)o error:(NSError **)e;
@end

typedef NSString *NSLocaleKey;
FOUNDATION_EXPORT NSString *const NSCurrentLocaleDidChangeNotification;
FOUNDATION_EXPORT NSString *const NSLocaleIdentifier, *const NSLocaleLanguageCode, *const NSLocaleCountryCode, *const NSLocaleScriptCode, *const NSLocaleVariantCode, *const NSLocaleExemplarCharacterSet, *const NSLocaleCalendar,
    *const NSLocaleCollationIdentifier, *const NSLocaleUsesMetricSystem, *const NSLocaleMeasurementSystem, *const NSLocaleDecimalSeparator, *const NSLocaleGroupingSeparator, *const NSLocaleCurrencySymbol, *const NSLocaleCurrencyCode,
    *const NSLocaleCollatorIdentifier, *const NSLocaleQuotationBeginDelimiterKey, *const NSLocaleQuotationEndDelimiterKey, *const NSLocaleAlternateQuotationBeginDelimiterKey, *const NSLocaleAlternateQuotationEndDelimiterKey;
typedef NS_ENUM(NSUInteger, NSLocaleLanguageDirection) { NSLocaleLanguageDirectionUnknown, NSLocaleLanguageDirectionLeftToRight, NSLocaleLanguageDirectionRightToLeft, NSLocaleLanguageDirectionTopToBottom, NSLocaleLanguageDirectionBottomToTop };
@interface NSLocale : NSObject <NSCopying, NSSecureCoding>
- (id)objectForKey:(NSString *)key;
- (NSString *)displayNameForKey:(NSString *)key value:(id)v;
- (instancetype)initWithLocaleIdentifier:(NSString *)s;
@end
@interface NSLocale (NSExtendedLocale)
@property (readonly, copy) NSString *localeIdentifier, *languageCode, *countryCode, *regionCode, *scriptCode, *variantCode, *collationIdentifier, *collatorIdentifier, *decimalSeparator, *groupingSeparator, *currencySymbol, *currencyCode,
    *calendarIdentifier, *quotationBeginDelimiter, *quotationEndDelimiter;
@property (readonly) BOOL usesMetricSystem;
- (NSString *)localizedStringForLocaleIdentifier:(NSString *)s;
- (NSString *)localizedStringForLanguageCode:(NSString *)s;
- (NSString *)localizedStringForCountryCode:(NSString *)s;
- (NSString *)localizedStringForCurrencyCode:(NSString *)s;
+ (NSLocale *)autoupdatingCurrentLocale;
+ (NSLocale *)currentLocale;
+ (NSLocale *)systemLocale;
+ (instancetype)localeWithLocaleIdentifier:(NSString *)s;
+ (NSArray *)availableLocaleIdentifiers;
+ (NSArray *)ISOLanguageCodes;
+ (NSArray *)ISOCountryCodes;
+ (NSArray *)ISOCurrencyCodes;
+ (NSArray *)commonISOCurrencyCodes;
+ (NSArray *)preferredLanguages;
+ (NSDictionary *)componentsFromLocaleIdentifier:(NSString *)s;
+ (NSString *)localeIdentifierFromComponents:(NSDictionary *)d;
+ (NSString *)canonicalLocaleIdentifierFromString:(NSString *)s;
+ (NSString *)canonicalLanguageIdentifierFromString:(NSString *)s;
+ (NSLocaleLanguageDirection)characterDirectionForLanguage:(NSString *)s;
+ (NSLocaleLanguageDirection)lineDirectionForLanguage:(NSString *)s;
@end

typedef NS_ENUM(NSInteger, NSTimeZoneNameStyle) { NSTimeZoneNameStyleStandard, NSTimeZoneNameStyleShortStandard, NSTimeZoneNameStyleDaylightSaving, NSTimeZoneNameStyleShortDaylightSaving, NSTimeZoneNameStyleGeneric, NSTimeZoneNameStyleShortGeneric };
FOUNDATION_EXPORT NSString *const NSSystemTimeZoneDidChangeNotification;
@interface NSTimeZone : NSObject <NSCopying, NSSecureCoding>
@property (readonly, copy) NSString *name;
@property (readonly, copy) NSData *data;
- (NSInteger)secondsFromGMTForDate:(NSDate *)d;
- (NSString *)abbreviationForDate:(NSDate *)d;
- (BOOL)isDaylightSavingTimeForDate:(NSDate *)d;
- (NSTimeInterval)daylightSavingTimeOffsetForDate:(NSDate *)d;
- (NSDate *)nextDaylightSavingTimeTransitionAfterDate:(NSDate *)d;
@end
@interface NSTimeZone (NSExtendedTimeZone)
+ (NSTimeZone *)systemTimeZone;
+ (void)resetSystemTimeZone;
+ (NSTimeZone *)defaultTimeZone;
+ (void)setDefaultTimeZone:(NSTimeZone *)z;
+ (NSTimeZone *)localTimeZone;
+ (NSArray *)knownTimeZoneNames;
+ (NSDictionary *)abbreviationDictionary;
+ (void)setAbbreviationDictionary:(NSDictionary *)d;
@property (readonly) NSInteger secondsFromGMT;
@property (readonly, copy) NSString *abbreviation;
@property (readonly, getter=isDaylightSavingTime) BOOL daylightSavingTime;
@property (readonly) NSTimeInterval daylightSavingTimeOffset;
@property (readonly, copy) NSDate *nextDaylightSavingTimeTransition;
- (BOOL)isEqualToTimeZone:(NSTimeZone *)z;
- (NSString *)localizedName:(NSTimeZoneNameStyle)s locale:(NSLocale *)l;
+ (instancetype)timeZoneWithName:(NSString *)n;
+ (instancetype)timeZoneWithName:(NSString *)n data:(NSData *)d;
- (instancetype)initWithName:(NSString *)n;
- (instancetype)initWithName:(NSString *)n data:(NSData *)d;
+ (instancetype)timeZoneForSecondsFromGMT:(NSInteger)s;
+ (instancetype)timeZoneWithAbbreviation:(NSString *)a;
@end

@interface NSTimer : NSObject
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t invocation:(NSInvocation *)i repeats:(BOOL)r;
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t invocation:(NSInvocation *)i repeats:(BOOL)r;
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r;
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r;
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b;
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b;
- (instancetype)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b;
- (instancetype)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r;
- (void)fire;
@property (copy) NSDate *fireDate;
@property (readonly) NSTimeInterval timeInterval;
@property NSTimeInterval tolerance;
- (void)invalidate;
@property (readonly, getter=isValid) BOOL valid;
@property (readonly, retain) id userInfo;
@end

typedef NSString *NSRunLoopMode;
FOUNDATION_EXPORT NSRunLoopMode const NSDefaultRunLoopMode, NSRunLoopCommonModes;
@interface NSRunLoop : NSObject {
  CFRunLoopRef _loop;
  NSMutableArray *_waiting;
}
@property (class, readonly, retain) NSRunLoop *currentRunLoop, *mainRunLoop;
@property (readonly, copy) NSRunLoopMode currentMode;
- (CFRunLoopRef)getCFRunLoop;
- (void)addTimer:(NSTimer *)t forMode:(NSRunLoopMode)m;
- (NSDate *)limitDateForMode:(NSRunLoopMode)m;
- (void)acceptInputForMode:(NSRunLoopMode)m beforeDate:(NSDate *)d;
@end
@interface NSRunLoop (NSRunLoopConveniences)
- (void)run;
- (void)runUntilDate:(NSDate *)d;
- (BOOL)runMode:(NSRunLoopMode)m beforeDate:(NSDate *)d;
- (void)performInModes:(NSArray *)modes block:(void (^)(void))b;
- (void)performBlock:(void (^)(void))b;
- (void)performSelector:(SEL)s target:(id)o argument:(id)a order:(NSUInteger)n modes:(NSArray *)modes;
- (void)cancelPerformSelector:(SEL)s target:(id)o argument:(id)a;
- (void)cancelPerformSelectorsWithTarget:(id)o;
@end
@interface NSObject (NSDelayedPerforming)
- (void)performSelector:(SEL)s withObject:(id)a afterDelay:(NSTimeInterval)t inModes:(NSArray *)modes;
- (void)performSelector:(SEL)s withObject:(id)a afterDelay:(NSTimeInterval)t;
+ (void)cancelPreviousPerformRequestsWithTarget:(id)o selector:(SEL)s object:(id)a;
+ (void)cancelPreviousPerformRequestsWithTarget:(id)o;
@end

@interface NSIndexSet : NSObject <NSCopying, NSMutableCopying, NSSecureCoding> {
  NSRange *_ranges;
  NSUInteger _used, _room, _count;
}
+ (instancetype)indexSet;
+ (instancetype)indexSetWithIndex:(NSUInteger)i;
+ (instancetype)indexSetWithIndexesInRange:(NSRange)r;
- (instancetype)initWithIndexesInRange:(NSRange)r;
- (instancetype)initWithIndexSet:(NSIndexSet *)s;
- (instancetype)initWithIndex:(NSUInteger)i;
- (BOOL)isEqualToIndexSet:(NSIndexSet *)s;
@property (readonly) NSUInteger count, firstIndex, lastIndex;
- (NSUInteger)indexGreaterThanIndex:(NSUInteger)i;
- (NSUInteger)indexLessThanIndex:(NSUInteger)i;
- (NSUInteger)indexGreaterThanOrEqualToIndex:(NSUInteger)i;
- (NSUInteger)indexLessThanOrEqualToIndex:(NSUInteger)i;
- (NSUInteger)getIndexes:(NSUInteger *)to maxCount:(NSUInteger)n inIndexRange:(NSRangePointer)r;
- (NSUInteger)countOfIndexesInRange:(NSRange)r;
- (BOOL)containsIndex:(NSUInteger)i;
- (BOOL)containsIndexesInRange:(NSRange)r;
- (BOOL)containsIndexes:(NSIndexSet *)s;
- (BOOL)intersectsIndexesInRange:(NSRange)r;
- (void)enumerateIndexesUsingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b;
- (void)enumerateIndexesWithOptions:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b;
- (void)enumerateIndexesInRange:(NSRange)r options:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b;
- (NSUInteger)indexPassingTest:(BOOL (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b;
- (NSIndexSet *)indexesPassingTest:(BOOL (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b;
- (void)enumerateRangesUsingBlock:(void (NS_NOESCAPE ^)(NSRange r, BOOL *stop))b;
- (void)enumerateRangesWithOptions:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSRange r, BOOL *stop))b;
@end
@interface NSMutableIndexSet : NSIndexSet
- (void)addIndexes:(NSIndexSet *)s;
- (void)removeIndexes:(NSIndexSet *)s;
- (void)removeAllIndexes;
- (void)addIndex:(NSUInteger)i;
- (void)removeIndex:(NSUInteger)i;
- (void)addIndexesInRange:(NSRange)r;
- (void)removeIndexesInRange:(NSRange)r;
- (void)shiftIndexesStartingAtIndex:(NSUInteger)i by:(NSInteger)d;
@end
