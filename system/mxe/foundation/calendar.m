// NSCalendar and NSDateComponents.
#import "private.h"
#include "coding.h"
#include <CFCalendarPriv.h>
#include <CFDateComponents.h>
#include <CFDateFormatter.h>
#include "CFCalendar_Internal.h"
#define AUTO(o) [(id)(o) autorelease]

NSCalendarIdentifier const NSCalendarIdentifierGregorian = @"gregorian", NSCalendarIdentifierBuddhist = @"buddhist", NSCalendarIdentifierChinese = @"chinese", NSCalendarIdentifierCoptic = @"coptic", NSCalendarIdentifierEthiopicAmeteMihret = @"ethiopic",
    NSCalendarIdentifierEthiopicAmeteAlem = @"ethiopic-amete-alem", NSCalendarIdentifierHebrew = @"hebrew", NSCalendarIdentifierISO8601 = @"iso8601", NSCalendarIdentifierIndian = @"indian", NSCalendarIdentifierIslamic = @"islamic",
    NSCalendarIdentifierIslamicCivil = @"islamic-civil", NSCalendarIdentifierJapanese = @"japanese", NSCalendarIdentifierPersian = @"persian", NSCalendarIdentifierRepublicOfChina = @"roc", NSCalendarIdentifierIslamicTabular = @"islamic-tbla",
    NSCalendarIdentifierIslamicUmmAlQura = @"islamic-umalqura", NSGregorianCalendar = @"gregorian";
NSString *const NSCalendarDayChangedNotification = @"NSCalendarDayChangedNotification";

// ---- NSDateComponents

@interface NSDateComponents (MXEParts)
- (id)_initWithParts:(CFDateComponentsRef)p;
- (CFDateComponentsRef)_parts;
@end
static const struct { NSCalendarUnit unit; NSString *name; } units[] = {{NSCalendarUnitEra, @"Era"}, {NSCalendarUnitYear, @"Calendar Year"}, {NSCalendarUnitMonth, @"Month"}, {NSCalendarUnitDay, @"Day"}, {NSCalendarUnitHour, @"Hour"},
  {NSCalendarUnitMinute, @"Minute"}, {NSCalendarUnitSecond, @"Second"}, {NSCalendarUnitNanosecond, @"Nanosecond"}, {NSCalendarUnitQuarter, @"Quarter"}, {NSCalendarUnitYearForWeekOfYear, @"Week Year"}, {NSCalendarUnitWeekOfYear, @"Week of Year"},
  {NSCalendarUnitWeekOfMonth, @"Week of Month"}, {NSCalendarUnitWeekday, @"Weekday"}, {NSCalendarUnitWeekdayOrdinal, @"Weekday Ordinal"}};
@implementation NSDateComponents
#define PARTS ((CFDateComponentsRef)_parts)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [self _initWithParts:CFDateComponentsCreate(DEFAULT)]; }
- (id)_initWithParts:(CFDateComponentsRef)p { if ((self = [super init])) _parts = p; else CFRelease(p); return self; }
- (CFDateComponentsRef)_parts { return PARTS; }
static const struct { NSCalendarUnit unit; NSString *key; } keys[] = {{NSCalendarUnitEra, @"NS.era"}, {NSCalendarUnitYear, @"NS.year"}, {NSCalendarUnitMonth, @"NS.month"}, {NSCalendarUnitDay, @"NS.day"}, {NSCalendarUnitHour, @"NS.hour"}, {NSCalendarUnitMinute, @"NS.minute"}, {NSCalendarUnitSecond, @"NS.second"}, {NSCalendarUnitNanosecond, @"NS.nanosecond"},
  {NSCalendarUnitQuarter, @"NS.quarter"}, {NSCalendarUnitYearForWeekOfYear, @"NS.yearForWOY"}, {NSCalendarUnitWeekOfYear, @"NS.weekOfYear"}, {NSCalendarUnitWeekOfMonth, @"NS.weekOfMonth"}, {NSCalendarUnitWeekday, @"NS.weekday"}, {NSCalendarUnitWeekdayOrdinal, @"NS.weekdayOrdinal"}};
- (id)initWithCoder:(NSCoder *)c { if ((self = [self init])) { for (size_t i = 0; i < sizeof keys / sizeof *keys; i++) if ([c containsValueForKey:keys[i].key]) [self setValue:[c decodeIntegerForKey:keys[i].key] forComponent:keys[i].unit]; id v; if ((v = DECODE(c, NSCalendar, @"NS.calendar"))) [self setCalendar:v]; if ((v = DECODE(c, NSTimeZone, @"NS.timezone"))) [self setTimeZone:v]; if ([c decodeBoolForKey:@"NS.isLeapMonth"]) [self setLeapMonth:YES]; } return self; }
- (void)encodeWithCoder:(NSCoder *)c { for (size_t i = 0; i < sizeof keys / sizeof *keys; i++) { NSInteger v = [self valueForComponent:keys[i].unit]; if (v != NSDateComponentUndefined) [c encodeInteger:v forKey:keys[i].key]; } if ([self calendar]) [c encodeObject:[self calendar] forKey:@"NS.calendar"]; if ([self timeZone]) [c encodeObject:[self timeZone] forKey:@"NS.timezone"]; if ([self isLeapMonth]) [c encodeBool:YES forKey:@"NS.isLeapMonth"]; }
- (void)dealloc { CFRelease(_parts); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [[[self class] alloc] _initWithParts:CFDateComponentsCreateCopy(DEFAULT, PARTS)]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSDateComponents class]] && CFEqual(PARTS, [o _parts])); }
- (NSUInteger)hash { return CFHash(_parts); }
- (NSString *)description {
  NSMutableString *s = [NSMutableString stringWithString:[super description]]; [s appendString:@" {"];
  if ([self calendar]) [s appendFormat:@"\n    Calendar: %@", [[self calendar] calendarIdentifier]];
  if ([self timeZone]) [s appendFormat:@"\n    TimeZone: %@", [[self timeZone] name]];
  for (size_t i = 0; i < sizeof units / sizeof *units; i++) { NSInteger v = [self valueForComponent:units[i].unit]; if (v != NSDateComponentUndefined) [s appendFormat:@"\n    %@: %ld", units[i].name, (long)v]; }
  [s appendString:@"}"]; return s;
}
- (NSInteger)valueForComponent:(NSCalendarUnit)u { return CFDateComponentsGetValue(PARTS, (CFCalendarUnit)u); }
- (void)setValue:(NSInteger)v forComponent:(NSCalendarUnit)u { CFDateComponentsSetValue(PARTS, (CFCalendarUnit)u, v); }
#define PART(get, set, unit) - (NSInteger)get { return [self valueForComponent:unit]; } - (void)set:(NSInteger)v { [self setValue:v forComponent:unit]; }
PART(era, setEra, NSCalendarUnitEra) PART(year, setYear, NSCalendarUnitYear) PART(month, setMonth, NSCalendarUnitMonth) PART(day, setDay, NSCalendarUnitDay) PART(hour, setHour, NSCalendarUnitHour) PART(minute, setMinute, NSCalendarUnitMinute)
PART(second, setSecond, NSCalendarUnitSecond) PART(nanosecond, setNanosecond, NSCalendarUnitNanosecond) PART(weekday, setWeekday, NSCalendarUnitWeekday) PART(weekdayOrdinal, setWeekdayOrdinal, NSCalendarUnitWeekdayOrdinal)
PART(quarter, setQuarter, NSCalendarUnitQuarter) PART(weekOfMonth, setWeekOfMonth, NSCalendarUnitWeekOfMonth) PART(weekOfYear, setWeekOfYear, NSCalendarUnitWeekOfYear) PART(yearForWeekOfYear, setYearForWeekOfYear, NSCalendarUnitYearForWeekOfYear)
PART(week, setWeek, NSCalendarUnitWeekOfYear)
- (BOOL)isLeapMonth { return CFDateComponentsIsLeapMonthSet(PARTS) && CFDateComponentsIsLeapMonth(PARTS); }
- (void)setLeapMonth:(BOOL)l { CFDateComponentsSetValue(PARTS, (CFCalendarUnit)kCFCalendarUnitLeapMonth, l); }
- (NSCalendar *)calendar { return AUTO(CFDateComponentsCopyCalendar(PARTS)); }
- (void)setCalendar:(NSCalendar *)c { c = [c copy]; CFDateComponentsSetCalendar(PARTS, (CFCalendarRef)c); [c release]; }
- (NSTimeZone *)timeZone { return AUTO(CFDateComponentsCopyTimeZone(PARTS)); }
- (void)setTimeZone:(NSTimeZone *)z { CFDateComponentsSetTimeZone(PARTS, (CFTimeZoneRef)z); }
- (NSDate *)date { return [[self calendar] dateFromComponents:self]; }
- (BOOL)isValidDate { return [self calendar] && CFDateComponentsIsValidDate(PARTS); }
- (BOOL)isValidDateInCalendar:(NSCalendar *)c { return CFDateComponentsIsValidDateInCalendar(PARTS, (CFCalendarRef)c); }
@end

// ---- NSCalendar

@interface __NSCFCalendar : NSCalendar
@end
@interface MXEPlaceholderCalendar : NSCalendar
@end
@implementation NSCalendar
#define CALENDAR ((CFCalendarRef)self)
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSCalendar class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderCalendar class], 0); return p; }
+ (BOOL)supportsSecureCoding { return YES; }
+ (NSCalendar *)currentCalendar { return AUTO(CFCalendarCopyCurrent()); }
+ (NSCalendar *)autoupdatingCurrentCalendar { return [self currentCalendar]; }
+ (NSCalendar *)calendarWithIdentifier:(NSString *)s { return [[[self alloc] initWithCalendarIdentifier:s] autorelease]; }
- (id)initWithCalendarIdentifier:(NSString *)s { return [super init]; }
- (id)init { return [self initWithCalendarIdentifier:NSCalendarIdentifierGregorian]; }
- (id)initWithCoder:(NSCoder *)c { NSString *n = DECODE(c, NSString, @"NS.identifier"); if ((self = [self initWithCalendarIdentifier:n ? n : NSCalendarIdentifierGregorian])) { id v; if ((v = DECODE(c, NSTimeZone, @"NS.timezone"))) [self setTimeZone:v]; if ((v = DECODE(c, NSLocale, @"NS.locale"))) [self setLocale:v]; if ([c containsValueForKey:@"NS.firstwkdy"]) [self setFirstWeekday:(NSUInteger)[c decodeIntegerForKey:@"NS.firstwkdy"]]; if ([c containsValueForKey:@"NS.mindays"]) [self setMinimumDaysInFirstWeek:(NSUInteger)[c decodeIntegerForKey:@"NS.mindays"]]; } return self; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self calendarIdentifier] forKey:@"NS.identifier"]; [c encodeObject:[self timeZone] forKey:@"NS.timezone"]; [c encodeObject:[self locale] forKey:@"NS.locale"]; [c encodeInteger:(NSInteger)[self firstWeekday] forKey:@"NS.firstwkdy"]; [c encodeInteger:(NSInteger)[self minimumDaysInFirstWeek] forKey:@"NS.mindays"]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFCalendarGetTypeID(); }
- (Class)classForCoder { return [NSCalendar class]; }
- (NSString *)calendarIdentifier { _MXEAbstract(self, _cmd); }

- (NSRange)minimumRangeOfUnit:(NSCalendarUnit)u { return ns_range(CFCalendarGetMinimumRangeOfUnit(CALENDAR, u)); }
- (NSRange)maximumRangeOfUnit:(NSCalendarUnit)u { return ns_range(CFCalendarGetMaximumRangeOfUnit(CALENDAR, u)); }
- (NSRange)rangeOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forDate:(NSDate *)d { return ns_range(CFCalendarGetRangeOfUnit(CALENDAR, a, b, [d timeIntervalSinceReferenceDate])); }
- (NSUInteger)ordinalityOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forDate:(NSDate *)d { CFIndex i = CFCalendarGetOrdinalityOfUnit(CALENDAR, a, b, [d timeIntervalSinceReferenceDate]); return i == kCFNotFound ? NSNotFound : (NSUInteger)i; }
- (BOOL)rangeOfUnit:(NSCalendarUnit)u startDate:(NSDate **)start interval:(NSTimeInterval *)t forDate:(NSDate *)d {
  double s = 0, i = 0; if (!CFCalendarGetTimeRangeOfUnit(CALENDAR, u, [d timeIntervalSinceReferenceDate], &s, &i)) return NO;
  if (start) *start = [NSDate dateWithTimeIntervalSinceReferenceDate:s];
  if (t) *t = i;
  return YES;
}
- (NSDate *)dateFromComponents:(NSDateComponents *)c { CHECK_NIL(c); return AUTO(CFCalendarCreateDateFromComponents(DEFAULT, CALENDAR, [c _parts])); }
- (NSDateComponents *)components:(NSCalendarUnit)u fromDate:(NSDate *)d {
  CHECK_NIL(d); CFDateComponentsRef p = CFCalendarCreateDateComponentsFromDate(DEFAULT, CALENDAR, u, (CFDateRef)d);
  return p ? [[[NSDateComponents alloc] _initWithParts:p] autorelease] : nil;
}
- (NSDate *)dateByAddingComponents:(NSDateComponents *)c toDate:(NSDate *)d options:(NSCalendarOptions)o { CHECK_NIL(c); CHECK_NIL(d); return AUTO(_CFCalendarCreateDateByAddingDateComponentsToDate(DEFAULT, CALENDAR, [c _parts], (CFDateRef)d, o)); }
- (NSDateComponents *)components:(NSCalendarUnit)u fromDate:(NSDate *)a toDate:(NSDate *)b options:(NSCalendarOptions)o {
  CHECK_NIL(a); CHECK_NIL(b);
  // From the largest unit to the smallest: each gets what the ones before left.
  static const struct { NSCalendarUnit unit; char letter; } order[] = {{NSCalendarUnitEra, 'G'}, {NSCalendarUnitYear, 'y'}, {NSCalendarUnitYearForWeekOfYear, 'Y'}, {NSCalendarUnitQuarter, 'Q'}, {NSCalendarUnitMonth, 'M'}, {NSCalendarUnitWeekOfYear, 'w'},
    {NSWeekCalendarUnit, '^'}, {NSCalendarUnitWeekOfMonth, 'W'}, {NSCalendarUnitDay, 'd'}, {NSCalendarUnitWeekday, 'E'}, {NSCalendarUnitWeekdayOrdinal, 'F'}, {NSCalendarUnitHour, 'H'}, {NSCalendarUnitMinute, 'm'}, {NSCalendarUnitSecond, 's'}, {NSCalendarUnitNanosecond, '#'}};
  enum { N = sizeof order / sizeof *order }; char letters[N + 1]; int32_t values[N] = {0}, *to[N]; NSCalendarUnit which[N]; int n = 0;
  for (int i = 0; i < N; i++) if (u & order[i].unit) { letters[n] = order[i].letter; which[n] = order[i].unit; to[n] = &values[n]; n++; }
  letters[n] = 0; NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease];
  if (n && !_CFCalendarGetComponentDifferenceV(CALENDAR, [a timeIntervalSinceReferenceDate], [b timeIntervalSinceReferenceDate], o, letters, to, n)) return nil;
  for (int i = 0; i < n; i++) [c setValue:values[i] forComponent:which[i] == NSWeekCalendarUnit ? NSCalendarUnitWeekOfYear : which[i]];
  if (u & NSCalendarUnitCalendar) [c setCalendar:self];
  if (u & NSCalendarUnitTimeZone) [c setTimeZone:[self timeZone]];
  return c;
}
- (NSInteger)component:(NSCalendarUnit)u fromDate:(NSDate *)d { return [[self components:u fromDate:d] valueForComponent:u]; }
- (NSDate *)dateWithEra:(NSInteger)e year:(NSInteger)y month:(NSInteger)m day:(NSInteger)d hour:(NSInteger)h minute:(NSInteger)n second:(NSInteger)s nanosecond:(NSInteger)f {
  NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease];
  [c setEra:e]; [c setYear:y]; [c setMonth:m]; [c setDay:d]; [c setHour:h]; [c setMinute:n]; [c setSecond:s]; [c setNanosecond:f]; return [self dateFromComponents:c];
}
- (NSDate *)startOfDayForDate:(NSDate *)d { NSDate *s = nil; return [self rangeOfUnit:NSCalendarUnitDay startDate:&s interval:NULL forDate:d] ? s : d; }
- (NSDateComponents *)componentsInTimeZone:(NSTimeZone *)z fromDate:(NSDate *)d { NSCalendar *c = [[self copy] autorelease]; [c setTimeZone:z]; return [c components:NSCalendarUnitCalendar | NSCalendarUnitTimeZone | 0xFEFE fromDate:d]; }
- (NSComparisonResult)compareDate:(NSDate *)a toDate:(NSDate *)b toUnitGranularity:(NSCalendarUnit)u {
  NSDate *s = nil, *t = nil; if (u == NSCalendarUnitNanosecond) return [a compare:b];
  return [self rangeOfUnit:u startDate:&s interval:NULL forDate:a] && [self rangeOfUnit:u startDate:&t interval:NULL forDate:b] ? [s compare:t] : [a compare:b];
}
- (BOOL)isDate:(NSDate *)a equalToDate:(NSDate *)b toUnitGranularity:(NSCalendarUnit)u { return [self compareDate:a toDate:b toUnitGranularity:u] == NSOrderedSame; }
- (BOOL)isDate:(NSDate *)a inSameDayAsDate:(NSDate *)b { return [self isDate:a equalToDate:b toUnitGranularity:NSCalendarUnitDay]; }
static BOOL near_today(NSCalendar *c, NSDate *d, NSInteger days) { return [c isDate:d inSameDayAsDate:[c dateByAddingUnit:NSCalendarUnitDay value:days toDate:[NSDate date] options:0]]; }
- (BOOL)isDateInToday:(NSDate *)d { return near_today(self, d, 0); }
- (BOOL)isDateInYesterday:(NSDate *)d { return near_today(self, d, -1); }
- (BOOL)isDateInTomorrow:(NSDate *)d { return near_today(self, d, 1); }
- (BOOL)isDateInWeekend:(NSDate *)d { return _CFCalendarIsDateInWeekend(CALENDAR, (CFDateRef)d); }
- (void)enumerateDatesStartingAfterDate:(NSDate *)d matchingComponents:(NSDateComponents *)c options:(NSCalendarOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSDate *d, BOOL exact, BOOL *stop))b {
  if (!(o & (NSCalendarMatchStrictly | NSCalendarMatchNextTime | NSCalendarMatchNextTimePreservingSmallerUnits | NSCalendarMatchPreviousTimePreservingSmallerUnits)))
    _MXERaise(NSInvalidArgumentException, @"*** -[%@ %s]: options %#lx do not say how to match", [self class], sel_getName(_cmd), (unsigned long)o);
  _CFCalendarEnumerateDates(CALENDAR, (CFDateRef)d, [c _parts], o, ^(CFDateRef found, Boolean exact, Boolean *stop) { BOOL end = NO; b((NSDate *)found, exact, &end); if (end) *stop = true; });
}
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingComponents:(NSDateComponents *)c options:(NSCalendarOptions)o {
  __block NSDate *found = nil; [self enumerateDatesStartingAfterDate:d matchingComponents:c options:o usingBlock:^(NSDate *x, BOOL exact, BOOL *stop) { found = [x retain]; *stop = YES; }]; return [found autorelease];
}
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingUnit:(NSCalendarUnit)u value:(NSInteger)v options:(NSCalendarOptions)o { NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease]; [c setValue:v forComponent:u]; return [self nextDateAfterDate:d matchingComponents:c options:o]; }
- (NSDate *)nextDateAfterDate:(NSDate *)d matchingHour:(NSInteger)h minute:(NSInteger)m second:(NSInteger)s options:(NSCalendarOptions)o {
  NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease]; [c setHour:h]; [c setMinute:m]; [c setSecond:s]; return [self nextDateAfterDate:d matchingComponents:c options:o];
}
- (NSDate *)dateByAddingUnit:(NSCalendarUnit)u value:(NSInteger)v toDate:(NSDate *)d options:(NSCalendarOptions)o { NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease]; [c setValue:v forComponent:u]; return [self dateByAddingComponents:c toDate:d options:o]; }
- (NSDate *)dateBySettingHour:(NSInteger)h minute:(NSInteger)m second:(NSInteger)s ofDate:(NSDate *)d options:(NSCalendarOptions)o {
  if (!(o & 0x702)) o |= NSCalendarMatchNextTime;
  NSDate *day = [self startOfDayForDate:d], *r = [self nextDateAfterDate:[day dateByAddingTimeInterval:-0.5] matchingHour:h minute:m second:s options:o & ~(NSUInteger)NSCalendarSearchBackwards];
  return r && [self isDate:r inSameDayAsDate:d] ? r : nil;
}
- (BOOL)date:(NSDate *)d matchesComponents:(NSDateComponents *)c { return CFDateComponentsDateMatchesComponents([c _parts], CALENDAR, (CFDateRef)d); }

static id symbol(NSCalendar *c, CFStringRef key) {
  NSLocale *l = [c locale]; CFDateFormatterRef f = CFDateFormatterCreate(DEFAULT, (CFLocaleRef)(l ? l : [NSLocale systemLocale]), kCFDateFormatterNoStyle, kCFDateFormatterNoStyle);
  CFDateFormatterSetProperty(f, kCFDateFormatterCalendarKey, (CFTypeRef)c); id s = (id)CFDateFormatterCopyProperty(f, key); CFRelease(f); return [s autorelease];
}
#define SYMBOLS(name, key) - (NSArray *)name { return symbol(self, kCFDateFormatter##key##Key); }
SYMBOLS(eraSymbols, EraSymbols) SYMBOLS(longEraSymbols, LongEraSymbols) SYMBOLS(monthSymbols, MonthSymbols) SYMBOLS(shortMonthSymbols, ShortMonthSymbols) SYMBOLS(veryShortMonthSymbols, VeryShortMonthSymbols) SYMBOLS(standaloneMonthSymbols, StandaloneMonthSymbols)
SYMBOLS(shortStandaloneMonthSymbols, ShortStandaloneMonthSymbols) SYMBOLS(veryShortStandaloneMonthSymbols, VeryShortStandaloneMonthSymbols) SYMBOLS(weekdaySymbols, WeekdaySymbols) SYMBOLS(shortWeekdaySymbols, ShortWeekdaySymbols)
SYMBOLS(veryShortWeekdaySymbols, VeryShortWeekdaySymbols) SYMBOLS(standaloneWeekdaySymbols, StandaloneWeekdaySymbols) SYMBOLS(shortStandaloneWeekdaySymbols, ShortStandaloneWeekdaySymbols) SYMBOLS(veryShortStandaloneWeekdaySymbols, VeryShortStandaloneWeekdaySymbols)
SYMBOLS(quarterSymbols, QuarterSymbols) SYMBOLS(shortQuarterSymbols, ShortQuarterSymbols) SYMBOLS(standaloneQuarterSymbols, StandaloneQuarterSymbols) SYMBOLS(shortStandaloneQuarterSymbols, ShortStandaloneQuarterSymbols)
- (NSString *)AMSymbol { return symbol(self, kCFDateFormatterAMSymbolKey); }
- (NSString *)PMSymbol { return symbol(self, kCFDateFormatterPMSymbolKey); }
@end
@implementation MXEPlaceholderCalendar
PLACEHOLDER_OBJECT
- (id)initWithCalendarIdentifier:(NSString *)s { return s ? (id)CFCalendarCreateWithIdentifier(DEFAULT, (CFStringRef)s) : nil; }
@end
@implementation __NSCFCalendar
CF_OBJECT
- (id)copyWithZone:(NSZone *)z { return (id)_CFCalendarCreateCopy(DEFAULT, CALENDAR); }
- (BOOL)isEqual:(id)o { return o == self || (o && _CFGetNonObjCTypeID((CFTypeRef)self) == CFGetTypeID((CFTypeRef)o) && _CFNonObjCEqual(CALENDAR, (CFTypeRef)o)); }
- (NSUInteger)hash { return _CFNonObjCHash(CALENDAR); }
- (NSString *)calendarIdentifier { return (NSString *)CFCalendarGetIdentifier(CALENDAR); }
- (NSLocale *)locale { return AUTO(CFCalendarCopyLocale(CALENDAR)); }
- (void)setLocale:(NSLocale *)l { CFCalendarSetLocale(CALENDAR, (CFLocaleRef)(l ? l : [NSLocale systemLocale])); }
- (NSTimeZone *)timeZone { return AUTO(CFCalendarCopyTimeZone(CALENDAR)); }
- (void)setTimeZone:(NSTimeZone *)z { CFCalendarSetTimeZone(CALENDAR, (CFTimeZoneRef)(z ? z : [NSTimeZone defaultTimeZone])); }
- (NSUInteger)firstWeekday { return (NSUInteger)CFCalendarGetFirstWeekday(CALENDAR); }
- (void)setFirstWeekday:(NSUInteger)d { CFCalendarSetFirstWeekday(CALENDAR, (CFIndex)d); }
- (NSUInteger)minimumDaysInFirstWeek { return (NSUInteger)CFCalendarGetMinimumDaysInFirstWeek(CALENDAR); }
- (void)setMinimumDaysInFirstWeek:(NSUInteger)d { CFCalendarSetMinimumDaysInFirstWeek(CALENDAR, (CFIndex)d); }
@end
