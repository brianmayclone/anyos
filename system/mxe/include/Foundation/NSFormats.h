/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSCalendar.h>
#include <Foundation/NSCoder.h>
typedef NS_ENUM(NSInteger, NSFormattingContext) { NSFormattingContextUnknown, NSFormattingContextDynamic, NSFormattingContextStandalone, NSFormattingContextListItem, NSFormattingContextBeginningOfSentence, NSFormattingContextMiddleOfSentence };
@class NSAttributedString;
@interface NSFormatter : NSObject <NSCopying, NSCoding>
- (NSString *)stringForObjectValue:(id)o;
- (NSAttributedString *)attributedStringForObjectValue:(id)o withDefaultAttributes:(NSDictionary *)a;
- (NSString *)editingStringForObjectValue:(id)o;
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s errorDescription:(NSString **)e;
- (BOOL)isPartialStringValid:(NSString *)s newEditingString:(NSString **)n errorDescription:(NSString **)e;
- (BOOL)isPartialStringValid:(NSString **)s proposedSelectedRange:(NSRangePointer)r originalString:(NSString *)o originalSelectedRange:(NSRange)q errorDescription:(NSString **)e;
@end

typedef NS_ENUM(NSUInteger, NSNumberFormatterStyle) { NSNumberFormatterNoStyle, NSNumberFormatterDecimalStyle, NSNumberFormatterCurrencyStyle, NSNumberFormatterPercentStyle, NSNumberFormatterScientificStyle, NSNumberFormatterSpellOutStyle, NSNumberFormatterOrdinalStyle, NSNumberFormatterCurrencyISOCodeStyle = 8, NSNumberFormatterCurrencyPluralStyle, NSNumberFormatterCurrencyAccountingStyle };
typedef NS_ENUM(NSUInteger, NSNumberFormatterBehavior) { NSNumberFormatterBehaviorDefault = 0, NSNumberFormatterBehavior10_0 = 1000, NSNumberFormatterBehavior10_4 = 1040 };
typedef NS_ENUM(NSUInteger, NSNumberFormatterPadPosition) { NSNumberFormatterPadBeforePrefix, NSNumberFormatterPadAfterPrefix, NSNumberFormatterPadBeforeSuffix, NSNumberFormatterPadAfterSuffix };
typedef NS_ENUM(NSUInteger, NSNumberFormatterRoundingMode) { NSNumberFormatterRoundCeiling, NSNumberFormatterRoundFloor, NSNumberFormatterRoundDown, NSNumberFormatterRoundUp, NSNumberFormatterRoundHalfEven, NSNumberFormatterRoundHalfDown, NSNumberFormatterRoundHalfUp };
@interface NSNumberFormatter : NSFormatter { NSMutableDictionary *_set; NSLocale *_locale; NSString *_positive, *_negative; NSNumber *_least, *_most; NSUInteger _style, _behavior; void *_made; BOOL _floats, _partial; }
- (NSString *)stringFromNumber:(NSNumber *)n;
- (NSNumber *)numberFromString:(NSString *)s;
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s range:(NSRange *)r error:(NSError **)e;
+ (NSString *)localizedStringFromNumber:(NSNumber *)n numberStyle:(NSNumberFormatterStyle)s;
@property NSNumberFormatterStyle numberStyle;
@property NSNumberFormatterBehavior formatterBehavior;
@property (copy) NSLocale *locale;
@property (copy) NSString *positiveFormat, *negativeFormat, *format;
@property (retain) NSNumber *minimum, *maximum;
@property BOOL allowsFloats, partialStringValidationEnabled;
@property BOOL usesGroupingSeparator, alwaysShowsDecimalSeparator, usesSignificantDigits;
@property (getter=isLenient) BOOL lenient;
@property NSUInteger minimumIntegerDigits, maximumIntegerDigits, minimumFractionDigits, maximumFractionDigits, minimumSignificantDigits, maximumSignificantDigits, groupingSize, secondaryGroupingSize, formatWidth;
@property NSNumberFormatterRoundingMode roundingMode;
@property NSNumberFormatterPadPosition paddingPosition;
@property (copy) NSNumber *multiplier, *roundingIncrement;
@property (copy) NSString *decimalSeparator, *currencyDecimalSeparator, *groupingSeparator, *currencyGroupingSeparator, *zeroSymbol, *notANumberSymbol, *positiveInfinitySymbol, *percentSymbol, *perMillSymbol, *minusSign, *plusSign, *currencyCode, *currencySymbol, *internationalCurrencySymbol, *exponentSymbol, *paddingCharacter, *positivePrefix, *positiveSuffix, *negativePrefix, *negativeSuffix;
@end

typedef NS_ENUM(NSUInteger, NSDateFormatterStyle) { NSDateFormatterNoStyle, NSDateFormatterShortStyle, NSDateFormatterMediumStyle, NSDateFormatterLongStyle, NSDateFormatterFullStyle };
typedef NS_ENUM(NSUInteger, NSDateFormatterBehavior) { NSDateFormatterBehaviorDefault = 0, NSDateFormatterBehavior10_0 = 1000, NSDateFormatterBehavior10_4 = 1040 };
@interface NSDateFormatter : NSFormatter { NSMutableDictionary *_set; NSLocale *_locale; NSString *_format; NSUInteger _date, _time, _behavior; void *_made; NSInteger _context; BOOL _relative; }
- (NSString *)stringFromDate:(NSDate *)d;
- (NSDate *)dateFromString:(NSString *)s;
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s range:(NSRange *)r error:(NSError **)e;
+ (NSString *)localizedStringFromDate:(NSDate *)d dateStyle:(NSDateFormatterStyle)a timeStyle:(NSDateFormatterStyle)b;
+ (NSString *)dateFormatFromTemplate:(NSString *)t options:(NSUInteger)o locale:(NSLocale *)l;
- (void)setLocalizedDateFormatFromTemplate:(NSString *)t;
@property NSDateFormatterStyle dateStyle, timeStyle;
@property NSDateFormatterBehavior formatterBehavior;
@property (copy) NSString *dateFormat;
@property (copy) NSLocale *locale;
@property (copy) NSTimeZone *timeZone;
@property (copy) NSCalendar *calendar;
@property (getter=isLenient) BOOL lenient;
@property BOOL doesRelativeDateFormatting, generatesCalendarDates;
@property NSFormattingContext formattingContext;
@property (copy) NSDate *twoDigitStartDate, *defaultDate, *gregorianStartDate;
@property (copy) NSString *AMSymbol, *PMSymbol;
@property (copy) NSArray *eraSymbols, *longEraSymbols, *monthSymbols, *shortMonthSymbols, *veryShortMonthSymbols, *standaloneMonthSymbols, *shortStandaloneMonthSymbols, *veryShortStandaloneMonthSymbols, *weekdaySymbols,
    *shortWeekdaySymbols, *veryShortWeekdaySymbols, *standaloneWeekdaySymbols, *shortStandaloneWeekdaySymbols, *veryShortStandaloneWeekdaySymbols, *quarterSymbols, *shortQuarterSymbols, *standaloneQuarterSymbols, *shortStandaloneQuarterSymbols;
@end

typedef NS_OPTIONS(NSUInteger, NSISO8601DateFormatOptions) { NSISO8601DateFormatWithYear = 1, NSISO8601DateFormatWithMonth = 2, NSISO8601DateFormatWithWeekOfYear = 4, NSISO8601DateFormatWithDay = 16, NSISO8601DateFormatWithTime = 32, NSISO8601DateFormatWithTimeZone = 64, NSISO8601DateFormatWithSpaceBetweenDateAndTime = 128,
  NSISO8601DateFormatWithDashSeparatorInDate = 256, NSISO8601DateFormatWithColonSeparatorInTime = 512, NSISO8601DateFormatWithColonSeparatorInTimeZone = 1024, NSISO8601DateFormatWithFractionalSeconds = 2048, NSISO8601DateFormatWithFullDate = 275, NSISO8601DateFormatWithFullTime = 1632, NSISO8601DateFormatWithInternetDateTime = 1907 };
@interface NSISO8601DateFormatter : NSFormatter { NSDateFormatter *_inner; NSUInteger _options; }
@property (copy) NSTimeZone *timeZone;
@property NSISO8601DateFormatOptions formatOptions;
- (NSString *)stringFromDate:(NSDate *)d;
- (NSDate *)dateFromString:(NSString *)s;
+ (NSString *)stringFromDate:(NSDate *)d timeZone:(NSTimeZone *)z formatOptions:(NSISO8601DateFormatOptions)o;
@end

typedef NS_OPTIONS(NSUInteger, NSByteCountFormatterUnits) { NSByteCountFormatterUseDefault = 0, NSByteCountFormatterUseBytes = 1, NSByteCountFormatterUseKB = 2, NSByteCountFormatterUseMB = 4, NSByteCountFormatterUseGB = 8, NSByteCountFormatterUseTB = 16, NSByteCountFormatterUsePB = 32, NSByteCountFormatterUseEB = 64, NSByteCountFormatterUseZB = 128, NSByteCountFormatterUseYBOrHigher = 0xFF00, NSByteCountFormatterUseAll = 0xFFFF };
typedef NS_ENUM(NSInteger, NSByteCountFormatterCountStyle) { NSByteCountFormatterCountStyleFile, NSByteCountFormatterCountStyleMemory, NSByteCountFormatterCountStyleDecimal, NSByteCountFormatterCountStyleBinary };
@interface NSByteCountFormatter : NSFormatter
+ (NSString *)stringFromByteCount:(long long)n countStyle:(NSByteCountFormatterCountStyle)s;
- (NSString *)stringFromByteCount:(long long)n;
@property NSByteCountFormatterUnits allowedUnits;
@property NSByteCountFormatterCountStyle countStyle;
@property BOOL allowsNonnumericFormatting, includesUnit, includesCount, includesActualByteCount, zeroPadsFractionDigits;
@property (getter=isAdaptive) BOOL adaptive;
@property NSFormattingContext formattingContext;
@end

typedef NS_ENUM(NSInteger, NSDateComponentsFormatterUnitsStyle) { NSDateComponentsFormatterUnitsStylePositional, NSDateComponentsFormatterUnitsStyleAbbreviated, NSDateComponentsFormatterUnitsStyleShort, NSDateComponentsFormatterUnitsStyleFull, NSDateComponentsFormatterUnitsStyleSpellOut, NSDateComponentsFormatterUnitsStyleBrief };
typedef NS_OPTIONS(NSUInteger, NSDateComponentsFormatterZeroFormattingBehavior) { NSDateComponentsFormatterZeroFormattingBehaviorNone = 0, NSDateComponentsFormatterZeroFormattingBehaviorDefault = 1, NSDateComponentsFormatterZeroFormattingBehaviorDropLeading = 2, NSDateComponentsFormatterZeroFormattingBehaviorDropMiddle = 4, NSDateComponentsFormatterZeroFormattingBehaviorDropTrailing = 8, NSDateComponentsFormatterZeroFormattingBehaviorDropAll = 14, NSDateComponentsFormatterZeroFormattingBehaviorPad = 1 << 16 };
@interface NSDateComponentsFormatter : NSFormatter
- (NSString *)stringFromDateComponents:(NSDateComponents *)c;
- (NSString *)stringFromDate:(NSDate *)a toDate:(NSDate *)b;
- (NSString *)stringFromTimeInterval:(NSTimeInterval)t;
+ (NSString *)localizedStringFromDateComponents:(NSDateComponents *)c unitsStyle:(NSDateComponentsFormatterUnitsStyle)s;
@property NSDateComponentsFormatterUnitsStyle unitsStyle;
@property NSCalendarUnit allowedUnits;
@property NSDateComponentsFormatterZeroFormattingBehavior zeroFormattingBehavior;
@property (copy) NSCalendar *calendar;
@property (copy) NSDate *referenceDate;
@property BOOL allowsFractionalUnits, collapsesLargestUnit, includesApproximationPhrase, includesTimeRemainingPhrase;
@property NSInteger maximumUnitCount;
@property NSFormattingContext formattingContext;
@end
