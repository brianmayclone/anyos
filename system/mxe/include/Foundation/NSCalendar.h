/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSPlaces.h>
@class NSCalendar;
typedef NSString *NSCalendarIdentifier;
FOUNDATION_EXPORT NSCalendarIdentifier const NSCalendarIdentifierGregorian, NSCalendarIdentifierBuddhist, NSCalendarIdentifierChinese, NSCalendarIdentifierCoptic, NSCalendarIdentifierEthiopicAmeteMihret, NSCalendarIdentifierEthiopicAmeteAlem,
    NSCalendarIdentifierHebrew, NSCalendarIdentifierISO8601, NSCalendarIdentifierIndian, NSCalendarIdentifierIslamic, NSCalendarIdentifierIslamicCivil, NSCalendarIdentifierJapanese, NSCalendarIdentifierPersian, NSCalendarIdentifierRepublicOfChina,
    NSCalendarIdentifierIslamicTabular, NSCalendarIdentifierIslamicUmmAlQura, NSGregorianCalendar;
FOUNDATION_EXPORT NSString *const NSCalendarDayChangedNotification;
typedef NS_OPTIONS(NSUInteger, NSCalendarUnit) {
  NSCalendarUnitEra = 1 << 1, NSCalendarUnitYear = 1 << 2, NSCalendarUnitMonth = 1 << 3, NSCalendarUnitDay = 1 << 4, NSCalendarUnitHour = 1 << 5, NSCalendarUnitMinute = 1 << 6, NSCalendarUnitSecond = 1 << 7, NSCalendarUnitWeekday = 1 << 9,
  NSCalendarUnitWeekdayOrdinal = 1 << 10, NSCalendarUnitQuarter = 1 << 11, NSCalendarUnitWeekOfMonth = 1 << 12, NSCalendarUnitWeekOfYear = 1 << 13, NSCalendarUnitYearForWeekOfYear = 1 << 14, NSCalendarUnitNanosecond = 1 << 15,
  NSCalendarUnitCalendar = 1 << 20, NSCalendarUnitTimeZone = 1 << 21,
  NSYearCalendarUnit = 1 << 2, NSMonthCalendarUnit = 1 << 3, NSDayCalendarUnit = 1 << 4, NSHourCalendarUnit = 1 << 5, NSMinuteCalendarUnit = 1 << 6, NSSecondCalendarUnit = 1 << 7, NSWeekCalendarUnit = 1 << 8, NSWeekdayCalendarUnit = 1 << 9
};
typedef NS_OPTIONS(NSUInteger, NSCalendarOptions) {
  NSCalendarWrapComponents = 1, NSCalendarMatchStrictly = 1 << 1, NSCalendarSearchBackwards = 1 << 2, NSCalendarMatchPreviousTimePreservingSmallerUnits = 1 << 8, NSCalendarMatchNextTimePreservingSmallerUnits = 1 << 9, NSCalendarMatchNextTime = 1 << 10,
  NSCalendarMatchFirst = 1 << 12, NSCalendarMatchLast = 1 << 13
};
enum { NSDateComponentUndefined = NSIntegerMax, NSUndefinedDateComponent = NSIntegerMax };

@interface NSDateComponents : NSObject <NSCopying, NSSecureCoding> { CFTypeRef _parts; }
@property (copy) NSCalendar *calendar;
@property (copy) NSTimeZone *timeZone;
@property NSInteger era, year, month, day, hour, minute, second, nanosecond, weekday, weekdayOrdinal, quarter, weekOfMonth, weekOfYear, yearForWeekOfYear;
@property (getter=isLeapMonth) BOOL leapMonth;
@property (readonly, copy) NSDate *date;
- (NSInteger)week;
- (void)setWeek:(NSInteger)v;
- (void)setValue:(NSInteger)v forComponent:(NSCalendarUnit)u;
- (NSInteger)valueForComponent:(NSCalendarUnit)u;
@property (readonly, getter=isValidDate) BOOL validDate;
- (BOOL)isValidDateInCalendar:(NSCalendar *)c;
@end

@interface NSCalendar : NSObject <NSCopying, NSSecureCoding>
+ (NSCalendar *)currentCalendar;
+ (NSCalendar *)autoupdatingCurrentCalendar;
+ (NSCalendar *)calendarWithIdentifier:(NSCalendarIdentifier)s;
- (id)initWithCalendarIdentifier:(NSCalendarIdentifier)s;
@property (readonly, copy) NSCalendarIdentifier calendarIdentifier;
@property (copy) NSLocale *locale;
@property (copy) NSTimeZone *timeZone;
@property NSUInteger firstWeekday, minimumDaysInFirstWeek;
@property (readonly, copy) NSArray *eraSymbols, *longEraSymbols, *monthSymbols, *shortMonthSymbols, *veryShortMonthSymbols, *standaloneMonthSymbols, *shortStandaloneMonthSymbols, *veryShortStandaloneMonthSymbols, *weekdaySymbols,
    *shortWeekdaySymbols, *veryShortWeekdaySymbols, *standaloneWeekdaySymbols, *shortStandaloneWeekdaySymbols, *veryShortStandaloneWeekdaySymbols, *quarterSymbols, *shortQuarterSymbols, *standaloneQuarterSymbols, *shortStandaloneQuarterSymbols;
@property (readonly, copy) NSString *AMSymbol, *PMSymbol;
- (NSRange)minimumRangeOfUnit:(NSCalendarUnit)u;
- (NSRange)maximumRangeOfUnit:(NSCalendarUnit)u;
- (NSRange)rangeOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forDate:(NSDate *)d;
- (NSUInteger)ordinalityOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forDate:(NSDate *)d;
- (BOOL)rangeOfUnit:(NSCalendarUnit)u startDate:(NSDate **)start interval:(NSTimeInterval *)t forDate:(NSDate *)d;
- (NSDate *)dateFromComponents:(NSDateComponents *)c;
- (NSDateComponents *)components:(NSCalendarUnit)u fromDate:(NSDate *)d;
- (NSDate *)dateByAddingComponents:(NSDateComponents *)c toDate:(NSDate *)d options:(NSCalendarOptions)o;
- (NSDateComponents *)components:(NSCalendarUnit)u fromDate:(NSDate *)a toDate:(NSDate *)b options:(NSCalendarOptions)o;
- (NSInteger)component:(NSCalendarUnit)u fromDate:(NSDate *)d;
- (NSDate *)dateWithEra:(NSInteger)e year:(NSInteger)y month:(NSInteger)m day:(NSInteger)d hour:(NSInteger)h minute:(NSInteger)n second:(NSInteger)s nanosecond:(NSInteger)f;
- (NSDate *)startOfDayForDate:(NSDate *)d;
- (NSDateComponents *)componentsInTimeZone:(NSTimeZone *)z fromDate:(NSDate *)d;
- (NSComparisonResult)compareDate:(NSDate *)a toDate:(NSDate *)b toUnitGranularity:(NSCalendarUnit)u;
- (BOOL)isDate:(NSDate *)a equalToDate:(NSDate *)b toUnitGranularity:(NSCalendarUnit)u;
- (BOOL)isDate:(NSDate *)a inSameDayAsDate:(NSDate *)b;
- (BOOL)isDateInToday:(NSDate *)d;
- (BOOL)isDateInYesterday:(NSDate *)d;
- (BOOL)isDateInTomorrow:(NSDate *)d;
- (BOOL)isDateInWeekend:(NSDate *)d;
- (void)enumerateDatesStartingAfterDate:(NSDate *)d matchingComponents:(NSDateComponents *)c options:(NSCalendarOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSDate *d, BOOL exact, BOOL *stop))b;
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingComponents:(NSDateComponents *)c options:(NSCalendarOptions)o;
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingUnit:(NSCalendarUnit)u value:(NSInteger)v options:(NSCalendarOptions)o;
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingHour:(NSInteger)h minute:(NSInteger)m second:(NSInteger)s options:(NSCalendarOptions)o;
- (NSDate *)dateByAddingUnit:(NSCalendarUnit)u value:(NSInteger)v toDate:(NSDate *)d options:(NSCalendarOptions)o;
- (NSDate *)dateBySettingHour:(NSInteger)h minute:(NSInteger)m second:(NSInteger)s ofDate:(NSDate *)d options:(NSCalendarOptions)o;
- (BOOL)date:(NSDate *)d matchesComponents:(NSDateComponents *)c;
@end
