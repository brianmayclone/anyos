// Formatters on top of those of CoreFoundation and ICU.
#import "../private.h"
#import "../coding.h"
#import <Foundation/NSFormats.h>
#include <CFDateFormatter.h>
#include <CFNumberFormatter.h>
#include <_foundation_unicode/unumberformatter.h>
#include <math.h>

static NSString *localized_failure(void) { return @"The value is invalid."; }
static NSError *formatting(NSString *s) { return [NSError errorWithDomain:NSCocoaErrorDomain code:2048 userInfo:[NSDictionary dictionaryWithObject:s ? s : @"" forKey:@"NSInvalidValue"]]; }

@implementation NSFormatter
- (id)initWithCoder:(NSCoder *)c { return [self init]; }
- (void)encodeWithCoder:(NSCoder *)c {}
- (id)copyWithZone:(NSZone *)z { return [[[self class] allocWithZone:z] init]; }
- (NSString *)stringForObjectValue:(id)o { _MXEAbstract(self, _cmd); }
- (NSAttributedString *)attributedStringForObjectValue:(id)o withDefaultAttributes:(NSDictionary *)a { return nil; }
- (NSString *)editingStringForObjectValue:(id)o { return [self stringForObjectValue:o]; }
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s errorDescription:(NSString **)e { _MXEAbstract(self, _cmd); }
- (BOOL)isPartialStringValid:(NSString *)s newEditingString:(NSString **)n errorDescription:(NSString **)e { return YES; }
- (BOOL)isPartialStringValid:(NSString **)s proposedSelectedRange:(NSRangePointer)r originalString:(NSString *)o originalSelectedRange:(NSRange)q errorDescription:(NSString **)e {
  NSString *n = nil; if ([self isPartialStringValid:*s newEditingString:&n errorDescription:e]) return YES;
  if (n) { *s = n; if (r) *r = NSMakeRange([n length], 0); } else { *s = o; if (r) *r = q; } return NO;
}
@end

// The CoreFoundation object is made when it is needed; a change of style or
// language throws it away. `_set` holds what the program chose itself.
#define SYNC @synchronized(_set)
#define OBJECT(type, get, set, name) - (type)get { return [self _get:(id)name]; } - (void)set:(type)v { [self _set:v key:(id)name]; }
#define FLAG(get, set, name) - (BOOL)get { return [[self _get:(id)name] boolValue]; } - (void)set:(BOOL)v { [self _set:[NSNumber numberWithBool:v] key:(id)name]; }
#define COUNT(type, get, set, name) - (type)get { return (type)[[self _get:(id)name] integerValue]; } - (void)set:(type)v { [self _set:[NSNumber numberWithInteger:(NSInteger)v] key:(id)name]; }

@interface NSNumberFormatter (MXEValues)
- (id)_get:(NSString *)k;
- (void)_set:(id)v key:(NSString *)k;
@end
// CoreFoundation compares the names of properties by their address, so names
// from an archive are replaced by its own.
static void restore(NSNumberFormatter *f, NSDictionary *from) {
  const CFStringRef names[] = {kCFNumberFormatterAlwaysShowDecimalSeparator, kCFNumberFormatterCurrencyCode, kCFNumberFormatterCurrencyDecimalSeparator, kCFNumberFormatterCurrencyGroupingSeparator, kCFNumberFormatterCurrencySymbol, kCFNumberFormatterDecimalSeparator, kCFNumberFormatterExponentSymbol, kCFNumberFormatterFormatWidth, kCFNumberFormatterGroupingSeparator, kCFNumberFormatterGroupingSize, kCFNumberFormatterInfinitySymbol, kCFNumberFormatterInternationalCurrencySymbol, kCFNumberFormatterIsLenient, kCFNumberFormatterMaxFractionDigits, kCFNumberFormatterMaxIntegerDigits, kCFNumberFormatterMaxSignificantDigits, kCFNumberFormatterMinFractionDigits, kCFNumberFormatterMinIntegerDigits, kCFNumberFormatterMinSignificantDigits, kCFNumberFormatterMinusSign, kCFNumberFormatterMultiplier, kCFNumberFormatterNaNSymbol, kCFNumberFormatterNegativePrefix, kCFNumberFormatterNegativeSuffix, kCFNumberFormatterPaddingCharacter, kCFNumberFormatterPaddingPosition, kCFNumberFormatterPerMillSymbol, kCFNumberFormatterPercentSymbol, kCFNumberFormatterPlusSign, kCFNumberFormatterPositivePrefix, kCFNumberFormatterPositiveSuffix, kCFNumberFormatterRoundingIncrement, kCFNumberFormatterRoundingMode, kCFNumberFormatterSecondaryGroupingSize, kCFNumberFormatterUseGroupingSeparator, kCFNumberFormatterUseSignificantDigits, kCFNumberFormatterZeroSymbol};
  if (![from isKindOfClass:[NSDictionary class]]) return;
  for (size_t i = 0; i < sizeof names / sizeof *names; i++) { id v = [from objectForKey:(id)names[i]], usual = v ? [f _get:(id)names[i]] : nil; if (v && [v isKindOfClass:[usual isKindOfClass:[NSNumber class]] || names[i] == kCFNumberFormatterMultiplier || names[i] == kCFNumberFormatterRoundingIncrement ? [NSNumber class] : [NSString class]]) [f _set:v key:(id)names[i]]; }
}
@implementation NSNumberFormatter
- (id)init { if ((self = [super init])) { _set = [[NSMutableDictionary alloc] init]; _floats = YES; _behavior = NSNumberFormatterBehavior10_4; } return self; }
- (void)dealloc { [_set release]; [_locale release]; [_positive release]; [_negative release]; [_least release]; [_most release]; if (_made) CFRelease(_made); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSNumberFormatter *f = [[[self class] allocWithZone:z] init]; SYNC { [f->_set setDictionary:_set]; f->_locale = [_locale copy]; f->_positive = [_positive copy]; f->_negative = [_negative copy]; f->_least = [_least retain]; f->_most = [_most retain]; f->_style = _style; f->_behavior = _behavior; f->_floats = _floats; f->_partial = _partial; } return f; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [self init])) return nil;
  NSDictionary *a = [c decodePropertyListForKey:@"NS.attributes"]; id v; if (![a isKindOfClass:[NSDictionary class]]) return self;
  _style = [[a objectForKey:@"numberStyle"] unsignedIntegerValue]; if ((v = [a objectForKey:@"positiveFormat"])) _positive = [v copy]; if ((v = [a objectForKey:@"negativeFormat"])) _negative = [v copy]; if ((v = [a objectForKey:@"allowsFloats"])) _floats = [v boolValue]; if ((v = [a objectForKey:@"minimum"])) _least = [v retain]; if ((v = [a objectForKey:@"maximum"])) _most = [v retain];
  if ((v = [a objectForKey:@"MXE.locale"])) _locale = [[NSLocale alloc] initWithLocaleIdentifier:v]; restore(self, [a objectForKey:@"MXE.values"]); return self;
}
- (void)encodeWithCoder:(NSCoder *)c { NSMutableDictionary *a = [NSMutableDictionary dictionary]; SYNC { [a setObject:[NSNumber numberWithUnsignedInteger:_style] forKey:@"numberStyle"]; [a setObject:[NSNumber numberWithBool:_floats] forKey:@"allowsFloats"]; [a setObject:[[_set copy] autorelease] forKey:@"MXE.values"]; if (_positive) [a setObject:_positive forKey:@"positiveFormat"]; if (_negative) [a setObject:_negative forKey:@"negativeFormat"]; if (_least) [a setObject:_least forKey:@"minimum"]; if (_most) [a setObject:_most forKey:@"maximum"]; if (_locale) [a setObject:[_locale localeIdentifier] forKey:@"MXE.locale"]; } [c encodeObject:a forKey:@"NS.attributes"]; }
- (CFNumberFormatterRef)_make {
  if (_made) return _made;
  _made = CFNumberFormatterCreate(DEFAULT, (CFLocaleRef)[self locale], (CFNumberFormatterStyle)_style);
  if (_positive || _negative) CFNumberFormatterSetFormat(_made, (CFStringRef)(_negative ? [NSString stringWithFormat:@"%@;%@", _positive ? _positive : @"#", _negative] : _positive));
  for (NSString *k in _set) CFNumberFormatterSetProperty(_made, (CFStringRef)k, (CFTypeRef)[_set objectForKey:k]);
  return _made;
}
- (void)_reset { if (_made) CFRelease(_made); _made = NULL; }
- (id)_get:(NSString *)k { SYNC { return [(id)CFNumberFormatterCopyProperty([self _make], (CFStringRef)k) autorelease]; } }
- (void)_set:(id)v key:(NSString *)k { v = [[v copy] autorelease]; SYNC { if (v) [_set setObject:v forKey:k]; else [_set removeObjectForKey:k]; [self _reset]; } }
- (NSString *)stringFromNumber:(NSNumber *)n { if (!n) return nil; SYNC { return [(id)CFNumberFormatterCreateStringWithNumber(DEFAULT, [self _make], (CFNumberRef)n) autorelease]; } }
- (NSString *)stringForObjectValue:(id)o { return [o isKindOfClass:[NSNumber class]] ? [self stringFromNumber:o] : nil; }
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s range:(NSRange *)r error:(NSError **)e {
  CFRange x = r ? cf_range(*r) : CFRangeMake(0, (CFIndex)[s length]); CFIndex all = x.length; id n = nil; if (s) SYNC { n = [(id)CFNumberFormatterCreateNumberFromString(DEFAULT, [self _make], (CFStringRef)s, &x, _floats ? 0 : kCFNumberFormatterParseIntegersOnly) autorelease]; }
  if (n && !r && x.length != all) n = nil;
  if (n && ((_least && [n compare:_least] < 0) || (_most && [n compare:_most] > 0))) n = nil;
  if (!n) { if (e) *e = formatting(s); return NO; }
  if (r) *r = ns_range(x); if (o) *o = n; return YES;
}
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s errorDescription:(NSString **)e { if ([self getObjectValue:o forString:s range:NULL error:NULL]) return YES; if (e) *e = localized_failure(); return NO; }
- (NSNumber *)numberFromString:(NSString *)s { id n = nil; return [self getObjectValue:&n forString:s range:NULL error:NULL] ? n : nil; }
+ (NSString *)localizedStringFromNumber:(NSNumber *)n numberStyle:(NSNumberFormatterStyle)s { NSNumberFormatter *f = [[[self alloc] init] autorelease]; [f setNumberStyle:s]; return [f stringFromNumber:n]; }
- (NSNumberFormatterStyle)numberStyle { return _style; }
- (void)setNumberStyle:(NSNumberFormatterStyle)s { SYNC { _style = s; [_positive release]; _positive = nil; [_negative release]; _negative = nil; [self _reset]; } }
- (NSNumberFormatterBehavior)formatterBehavior { return _behavior; }
- (void)setFormatterBehavior:(NSNumberFormatterBehavior)b { _behavior = b; }
- (NSLocale *)locale { return _locale ? _locale : [NSLocale currentLocale]; }
- (void)setLocale:(NSLocale *)l { l = [l copy]; SYNC { [_locale release]; _locale = l; [self _reset]; } }
- (NSString *)format { SYNC { return [[(NSString *)CFNumberFormatterGetFormat([self _make]) retain] autorelease]; } }
- (void)setFormat:(NSString *)f { NSArray *a = [f componentsSeparatedByString:@";"]; [self setPositiveFormat:[a firstObject]]; [self setNegativeFormat:[a count] > 1 ? [a lastObject] : nil]; }
- (NSString *)positiveFormat { return [[[self format] componentsSeparatedByString:@";"] firstObject]; }
- (void)setPositiveFormat:(NSString *)f { f = [f copy]; SYNC { [_positive release]; _positive = f; [self _reset]; } }
- (NSString *)negativeFormat { NSArray *a = [[self format] componentsSeparatedByString:@";"]; return [a count] > 1 ? [a lastObject] : [@"-" stringByAppendingString:[a firstObject]]; }
- (void)setNegativeFormat:(NSString *)f { f = [f copy]; SYNC { [_negative release]; _negative = f; [self _reset]; } }
- (NSNumber *)minimum { return _least; }
- (void)setMinimum:(NSNumber *)n { [n retain]; [_least release]; _least = n; }
- (NSNumber *)maximum { return _most; }
- (void)setMaximum:(NSNumber *)n { [n retain]; [_most release]; _most = n; }
- (BOOL)allowsFloats { return _floats; }
- (void)setAllowsFloats:(BOOL)b { _floats = b; }
- (BOOL)partialStringValidationEnabled { return _partial; }
- (BOOL)isPartialStringValidationEnabled { return _partial; }
- (void)setPartialStringValidationEnabled:(BOOL)b { _partial = b; }
- (BOOL)isPartialStringValid:(NSString *)s newEditingString:(NSString **)n errorDescription:(NSString **)e { return !_partial || ![s length] || [s isEqualToString:[self minusSign]] || [self numberFromString:s] != nil; }
FLAG(usesGroupingSeparator, setUsesGroupingSeparator, kCFNumberFormatterUseGroupingSeparator) FLAG(alwaysShowsDecimalSeparator, setAlwaysShowsDecimalSeparator, kCFNumberFormatterAlwaysShowDecimalSeparator) FLAG(usesSignificantDigits, setUsesSignificantDigits, kCFNumberFormatterUseSignificantDigits) FLAG(isLenient, setLenient, kCFNumberFormatterIsLenient)
COUNT(NSUInteger, minimumIntegerDigits, setMinimumIntegerDigits, kCFNumberFormatterMinIntegerDigits) COUNT(NSUInteger, maximumIntegerDigits, setMaximumIntegerDigits, kCFNumberFormatterMaxIntegerDigits)
COUNT(NSUInteger, minimumFractionDigits, _least_digits, kCFNumberFormatterMinFractionDigits) COUNT(NSUInteger, maximumFractionDigits, _most_digits, kCFNumberFormatterMaxFractionDigits)
// The smaller limit never stays above the larger one.
- (void)setMinimumFractionDigits:(NSUInteger)n { [self _least_digits:n]; if ([self maximumFractionDigits] < n) [self _most_digits:n]; }
- (void)setMaximumFractionDigits:(NSUInteger)n { if ([self minimumFractionDigits] > n) [self _least_digits:n]; [self _most_digits:n]; }
COUNT(NSUInteger, minimumSignificantDigits, setMinimumSignificantDigits, kCFNumberFormatterMinSignificantDigits) COUNT(NSUInteger, maximumSignificantDigits, setMaximumSignificantDigits, kCFNumberFormatterMaxSignificantDigits)
COUNT(NSUInteger, groupingSize, setGroupingSize, kCFNumberFormatterGroupingSize) COUNT(NSUInteger, secondaryGroupingSize, setSecondaryGroupingSize, kCFNumberFormatterSecondaryGroupingSize) COUNT(NSUInteger, formatWidth, setFormatWidth, kCFNumberFormatterFormatWidth)
COUNT(NSNumberFormatterRoundingMode, roundingMode, setRoundingMode, kCFNumberFormatterRoundingMode) COUNT(NSNumberFormatterPadPosition, paddingPosition, setPaddingPosition, kCFNumberFormatterPaddingPosition)
OBJECT(NSNumber *, multiplier, setMultiplier, kCFNumberFormatterMultiplier) OBJECT(NSNumber *, roundingIncrement, setRoundingIncrement, kCFNumberFormatterRoundingIncrement)
OBJECT(NSString *, decimalSeparator, setDecimalSeparator, kCFNumberFormatterDecimalSeparator) OBJECT(NSString *, currencyDecimalSeparator, setCurrencyDecimalSeparator, kCFNumberFormatterCurrencyDecimalSeparator) OBJECT(NSString *, groupingSeparator, setGroupingSeparator, kCFNumberFormatterGroupingSeparator) OBJECT(NSString *, currencyGroupingSeparator, setCurrencyGroupingSeparator, kCFNumberFormatterCurrencyGroupingSeparator)
OBJECT(NSString *, zeroSymbol, setZeroSymbol, kCFNumberFormatterZeroSymbol) OBJECT(NSString *, notANumberSymbol, setNotANumberSymbol, kCFNumberFormatterNaNSymbol) OBJECT(NSString *, positiveInfinitySymbol, setPositiveInfinitySymbol, kCFNumberFormatterInfinitySymbol) OBJECT(NSString *, percentSymbol, setPercentSymbol, kCFNumberFormatterPercentSymbol) OBJECT(NSString *, perMillSymbol, setPerMillSymbol, kCFNumberFormatterPerMillSymbol)
OBJECT(NSString *, minusSign, setMinusSign, kCFNumberFormatterMinusSign) OBJECT(NSString *, plusSign, setPlusSign, kCFNumberFormatterPlusSign) OBJECT(NSString *, currencyCode, setCurrencyCode, kCFNumberFormatterCurrencyCode) OBJECT(NSString *, currencySymbol, setCurrencySymbol, kCFNumberFormatterCurrencySymbol) OBJECT(NSString *, internationalCurrencySymbol, setInternationalCurrencySymbol, kCFNumberFormatterInternationalCurrencySymbol)
OBJECT(NSString *, exponentSymbol, setExponentSymbol, kCFNumberFormatterExponentSymbol) OBJECT(NSString *, paddingCharacter, setPaddingCharacter, kCFNumberFormatterPaddingCharacter) OBJECT(NSString *, positivePrefix, setPositivePrefix, kCFNumberFormatterPositivePrefix) OBJECT(NSString *, positiveSuffix, setPositiveSuffix, kCFNumberFormatterPositiveSuffix)
OBJECT(NSString *, negativePrefix, setNegativePrefix, kCFNumberFormatterNegativePrefix) OBJECT(NSString *, negativeSuffix, setNegativeSuffix, kCFNumberFormatterNegativeSuffix)
@end

@implementation NSDateFormatter
- (id)init { if ((self = [super init])) { _set = [[NSMutableDictionary alloc] init]; _behavior = NSDateFormatterBehavior10_4; } return self; }
- (void)dealloc { [_set release]; [_locale release]; [_format release]; if (_made) CFRelease(_made); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSDateFormatter *f = [[[self class] allocWithZone:z] init]; SYNC { [f->_set setDictionary:_set]; f->_locale = [_locale copy]; f->_format = [_format copy]; f->_date = _date; f->_time = _time; f->_behavior = _behavior; f->_context = _context; f->_relative = _relative; } return f; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [self init])) return nil;
  NSDictionary *a = [c decodePropertyListForKey:@"NS.attributes"]; if (![a isKindOfClass:[NSDictionary class]]) return self; id v; _date = [[a objectForKey:@"dateStyle"] unsignedIntegerValue]; _time = [[a objectForKey:@"timeStyle"] unsignedIntegerValue]; _format = [[a objectForKey:@"dateFormat"] copy]; _relative = [[a objectForKey:@"doesRelativeDateFormatting"] boolValue];
  if ((v = [a objectForKey:@"MXE.locale"])) _locale = [[NSLocale alloc] initWithLocaleIdentifier:v]; if ((v = [a objectForKey:@"MXE.zone"]) && (v = [NSTimeZone timeZoneWithName:v])) [self setTimeZone:v]; return self;
}
- (void)encodeWithCoder:(NSCoder *)c { NSMutableDictionary *a = [NSMutableDictionary dictionary]; SYNC { [a setObject:[NSNumber numberWithUnsignedInteger:_date] forKey:@"dateStyle"]; [a setObject:[NSNumber numberWithUnsignedInteger:_time] forKey:@"timeStyle"]; [a setObject:[NSNumber numberWithBool:_relative] forKey:@"doesRelativeDateFormatting"]; if (_format) [a setObject:_format forKey:@"dateFormat"]; if (_locale) [a setObject:[_locale localeIdentifier] forKey:@"MXE.locale"]; NSTimeZone *t = [_set objectForKey:(id)kCFDateFormatterTimeZoneKey]; if (t) [a setObject:[t name] forKey:@"MXE.zone"]; } [c encodeObject:a forKey:@"NS.attributes"]; }
- (CFDateFormatterRef)_make {
  if (_made) return _made;
  _made = CFDateFormatterCreate(DEFAULT, (CFLocaleRef)[self locale], (CFDateFormatterStyle)_date, (CFDateFormatterStyle)_time);
  // A calendar brings its own time zone, so it comes first.
  id calendar = [_set objectForKey:(id)kCFDateFormatterCalendarKey]; if (calendar) CFDateFormatterSetProperty(_made, kCFDateFormatterCalendarKey, (CFTypeRef)calendar);
  if (![_set objectForKey:(id)kCFDateFormatterTimeZoneKey]) CFDateFormatterSetProperty(_made, kCFDateFormatterTimeZoneKey, (CFTypeRef)(calendar ? [calendar timeZone] : [NSTimeZone defaultTimeZone]));
  if (_relative) CFDateFormatterSetProperty(_made, kCFDateFormatterDoesRelativeDateFormattingKey, kCFBooleanTrue);
  if (_format) CFDateFormatterSetFormat(_made, (CFStringRef)_format);
  for (NSString *k in _set) if (![k isEqualToString:(id)kCFDateFormatterCalendarKey]) CFDateFormatterSetProperty(_made, (CFStringRef)k, (CFTypeRef)[_set objectForKey:k]);
  return _made;
}
- (void)_reset { if (_made) CFRelease(_made); _made = NULL; }
- (id)_get:(NSString *)k { SYNC { return [(id)CFDateFormatterCopyProperty([self _make], (CFStringRef)k) autorelease]; } }
- (void)_set:(id)v key:(NSString *)k { v = [[v copy] autorelease]; SYNC { if (v) [_set setObject:v forKey:k]; else [_set removeObjectForKey:k]; [self _reset]; } }
- (NSString *)stringFromDate:(NSDate *)d { if (!d) return nil; SYNC { return [(id)CFDateFormatterCreateStringWithDate(DEFAULT, [self _make], (CFDateRef)d) autorelease]; } }
- (NSString *)stringForObjectValue:(id)o { return [o isKindOfClass:[NSDate class]] ? [self stringFromDate:o] : nil; }
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s range:(NSRange *)r error:(NSError **)e {
  CFRange x = r ? cf_range(*r) : CFRangeMake(0, (CFIndex)[s length]); CFIndex all = x.length; id d = nil; if (s) SYNC { d = [(id)CFDateFormatterCreateDateFromString(DEFAULT, [self _make], (CFStringRef)s, &x) autorelease]; }
  if (d && !r && x.length != all) d = nil;
  if (!d) { if (e) *e = formatting(s); return NO; }
  if (r) *r = ns_range(x); if (o) *o = d; return YES;
}
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s errorDescription:(NSString **)e { if ([self getObjectValue:o forString:s range:NULL error:NULL]) return YES; if (e) *e = localized_failure(); return NO; }
- (NSDate *)dateFromString:(NSString *)s { id d = nil; return [self getObjectValue:&d forString:s range:NULL error:NULL] ? d : nil; }
+ (NSString *)localizedStringFromDate:(NSDate *)d dateStyle:(NSDateFormatterStyle)a timeStyle:(NSDateFormatterStyle)b { NSDateFormatter *f = [[[self alloc] init] autorelease]; [f setDateStyle:a]; [f setTimeStyle:b]; return [f stringFromDate:d]; }
+ (NSString *)dateFormatFromTemplate:(NSString *)t options:(NSUInteger)o locale:(NSLocale *)l { return [(id)CFDateFormatterCreateDateFormatFromTemplate(DEFAULT, (CFStringRef)t, o, (CFLocaleRef)(l ? l : [NSLocale currentLocale])) autorelease]; }
- (void)setLocalizedDateFormatFromTemplate:(NSString *)t { [self setDateFormat:[NSDateFormatter dateFormatFromTemplate:t options:0 locale:[self locale]]]; }
#define STYLE(get, set, field) - (NSDateFormatterStyle)get { return field; } - (void)set:(NSDateFormatterStyle)s { SYNC { field = s; [_format release]; _format = nil; [self _reset]; } }
STYLE(dateStyle, setDateStyle, _date) STYLE(timeStyle, setTimeStyle, _time)
- (NSString *)dateFormat { SYNC { return _format ? [[_format retain] autorelease] : [[(NSString *)CFDateFormatterGetFormat([self _make]) retain] autorelease]; } }
- (void)setDateFormat:(NSString *)f { f = [f copy]; SYNC { [_format release]; _format = f; [self _reset]; } }
- (NSDateFormatterBehavior)formatterBehavior { return _behavior; }
- (void)setFormatterBehavior:(NSDateFormatterBehavior)b { _behavior = b; }
- (NSLocale *)locale { return _locale ? _locale : [NSLocale currentLocale]; }
- (void)setLocale:(NSLocale *)l { l = [l copy]; SYNC { [_locale release]; _locale = l; [self _reset]; } }
- (BOOL)doesRelativeDateFormatting { return _relative; }
- (void)setDoesRelativeDateFormatting:(BOOL)b { SYNC { _relative = b; [self _reset]; } }
- (BOOL)generatesCalendarDates { return NO; }
- (void)setGeneratesCalendarDates:(BOOL)b {}
- (NSFormattingContext)formattingContext { return _context; }
- (void)setFormattingContext:(NSFormattingContext)c { _context = c; }
FLAG(isLenient, setLenient, kCFDateFormatterIsLenientKey)
OBJECT(NSTimeZone *, timeZone, setTimeZone, kCFDateFormatterTimeZoneKey) OBJECT(NSCalendar *, calendar, setCalendar, kCFDateFormatterCalendarKey) OBJECT(NSDate *, twoDigitStartDate, setTwoDigitStartDate, kCFDateFormatterTwoDigitStartDateKey) OBJECT(NSDate *, defaultDate, setDefaultDate, kCFDateFormatterDefaultDateKey) OBJECT(NSDate *, gregorianStartDate, setGregorianStartDate, kCFDateFormatterGregorianStartDateKey)
OBJECT(NSString *, AMSymbol, setAMSymbol, kCFDateFormatterAMSymbolKey) OBJECT(NSString *, PMSymbol, setPMSymbol, kCFDateFormatterPMSymbolKey) OBJECT(NSArray *, eraSymbols, setEraSymbols, kCFDateFormatterEraSymbolsKey) OBJECT(NSArray *, longEraSymbols, setLongEraSymbols, kCFDateFormatterLongEraSymbolsKey)
#define NAMES(small, big) OBJECT(NSArray *, small##Symbols, set##big##Symbols, kCFDateFormatter##big##SymbolsKey)
NAMES(month, Month) NAMES(shortMonth, ShortMonth) NAMES(veryShortMonth, VeryShortMonth) NAMES(standaloneMonth, StandaloneMonth) NAMES(shortStandaloneMonth, ShortStandaloneMonth) NAMES(veryShortStandaloneMonth, VeryShortStandaloneMonth) NAMES(weekday, Weekday) NAMES(shortWeekday, ShortWeekday) NAMES(veryShortWeekday, VeryShortWeekday)
NAMES(standaloneWeekday, StandaloneWeekday) NAMES(shortStandaloneWeekday, ShortStandaloneWeekday) NAMES(veryShortStandaloneWeekday, VeryShortStandaloneWeekday) NAMES(quarter, Quarter) NAMES(shortQuarter, ShortQuarter) NAMES(standaloneQuarter, StandaloneQuarter) NAMES(shortStandaloneQuarter, ShortStandaloneQuarter)
@end

@implementation NSISO8601DateFormatter
- (void)_update {
  NSMutableString *f = [NSMutableString string]; NSUInteger o = _options; NSString *dash = o & NSISO8601DateFormatWithDashSeparatorInDate ? @"-" : @"", *colon = o & NSISO8601DateFormatWithColonSeparatorInTime ? @":" : @""; BOOL week = (o & NSISO8601DateFormatWithWeekOfYear) != 0;
#define PART(text) do { if ([f length]) [f appendString:dash]; [f appendString:text]; } while (0)
  if (o & NSISO8601DateFormatWithYear) PART(week ? @"YYYY" : @"yyyy");
  if (o & NSISO8601DateFormatWithMonth) PART(@"MM");
  if (week) PART(@"'W'ww");
  if (o & NSISO8601DateFormatWithDay) PART(week ? @"ee" : o & NSISO8601DateFormatWithMonth ? @"dd" : @"DDD");
#undef PART
  if (o & NSISO8601DateFormatWithTime) { if ([f length]) [f appendString:o & NSISO8601DateFormatWithSpaceBetweenDateAndTime ? @" " : @"'T'"]; [f appendFormat:@"HH%@mm%@ss", colon, colon]; if (o & NSISO8601DateFormatWithFractionalSeconds) [f appendString:@".SSS"]; }
  if (o & NSISO8601DateFormatWithTimeZone) [f appendString:o & NSISO8601DateFormatWithColonSeparatorInTimeZone ? @"XXXXX" : @"XXXX"];
  [_inner setDateFormat:f];
}
- (id)init { if ((self = [super init])) { _inner = [[NSDateFormatter alloc] init]; [_inner setLocale:[NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"]]; NSCalendar *c = [NSCalendar calendarWithIdentifier:NSCalendarIdentifierISO8601]; [_inner setCalendar:c]; [_inner setTimeZone:[NSTimeZone timeZoneForSecondsFromGMT:0]]; _options = NSISO8601DateFormatWithInternetDateTime; [self _update]; } return self; }
- (void)dealloc { [_inner release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSISO8601DateFormatter *f = [[[self class] allocWithZone:z] init]; [f setTimeZone:[self timeZone]]; [f setFormatOptions:_options]; return f; }
- (NSTimeZone *)timeZone { return [_inner timeZone]; }
- (void)setTimeZone:(NSTimeZone *)z { [_inner setTimeZone:z ? z : [NSTimeZone timeZoneForSecondsFromGMT:0]]; }
- (NSISO8601DateFormatOptions)formatOptions { return _options; }
- (void)setFormatOptions:(NSISO8601DateFormatOptions)o { _options = o; [self _update]; }
- (NSString *)stringFromDate:(NSDate *)d { return [_inner stringFromDate:d]; }
- (NSDate *)dateFromString:(NSString *)s { return [_inner dateFromString:s]; }
- (NSString *)stringForObjectValue:(id)o { return [_inner stringForObjectValue:o]; }
- (BOOL)getObjectValue:(id *)o forString:(NSString *)s errorDescription:(NSString **)e { return [_inner getObjectValue:o forString:s errorDescription:e]; }
+ (NSString *)stringFromDate:(NSDate *)d timeZone:(NSTimeZone *)z formatOptions:(NSISO8601DateFormatOptions)o { NSISO8601DateFormatter *f = [[[self alloc] init] autorelease]; [f setTimeZone:z]; [f setFormatOptions:o]; return [f stringFromDate:d]; }
@end

// ---- Numbers with a unit, in the words of the language.

static NSString *measured(NSLocale *l, double v, NSString *skeleton) {
  UErrorCode e = U_ZERO_ERROR; NSUInteger n = [skeleton length]; UniChar s[256]; if (n > 256) return nil; [skeleton getCharacters:s range:NSMakeRange(0, n)]; UChar text[256]; int32_t size = 0;
  UNumberFormatter *f = unumf_openForSkeletonAndLocale((const UChar *)s, (int32_t)n, [[l localeIdentifier] UTF8String], &e); UFormattedNumber *r = unumf_openResult(&e); unumf_formatDouble(f, v, r, &e); size = unumf_resultToString(r, text, 256, &e); if (r) unumf_closeResult(r); if (f) unumf_close(f);
  return U_SUCCESS(e) && size <= 256 ? [NSString stringWithCharacters:(const unichar *)text length:(NSUInteger)size] : nil;
}

static BOOL english(NSLocale *l) { NSString *s = [l localeIdentifier]; return ![s length] || [s hasPrefix:@"en"]; }
// macOS writes KB, and in English a plural that the data of ICU lacks.
static NSString *bytes(NSLocale *l, double v, NSString *precision, NSString *unit) {
  BOOL one = [unit isEqualToString:@"byte"]; NSString *s = measured(l, v, [NSString stringWithFormat:@"%@ rounding-mode-half-up unit/%@ %@", precision, unit, one ? @"unit-width-full-name" : @"unit-width-short"]);
  if (one && english(l) && fabs(v) != 1 && [s hasSuffix:@"byte"]) return [s stringByAppendingString:@"s"];
  return [s stringByReplacingOccurrencesOfString:@"kB" withString:@"KB"];
}

@implementation NSByteCountFormatter
@synthesize allowedUnits = _allowedUnits, countStyle = _countStyle, allowsNonnumericFormatting = _allowsNonnumericFormatting, includesUnit = _includesUnit, includesCount = _includesCount, includesActualByteCount = _includesActualByteCount, zeroPadsFractionDigits = _zeroPadsFractionDigits, adaptive = _adaptive, formattingContext = _formattingContext;
- (id)init { if ((self = [super init])) _allowsNonnumericFormatting = _includesUnit = _includesCount = _adaptive = YES; return self; }
- (id)copyWithZone:(NSZone *)z { NSByteCountFormatter *f = [[[self class] allocWithZone:z] init]; f->_allowedUnits = _allowedUnits; f->_countStyle = _countStyle; f->_allowsNonnumericFormatting = _allowsNonnumericFormatting; f->_includesUnit = _includesUnit; f->_includesCount = _includesCount; f->_includesActualByteCount = _includesActualByteCount; f->_zeroPadsFractionDigits = _zeroPadsFractionDigits; f->_adaptive = _adaptive; f->_formattingContext = _formattingContext; return f; }
+ (NSString *)stringFromByteCount:(long long)n countStyle:(NSByteCountFormatterCountStyle)s { NSByteCountFormatter *f = [[[self alloc] init] autorelease]; [f setCountStyle:s]; return [f stringFromByteCount:n]; }
- (NSString *)stringForObjectValue:(id)o { return [o isKindOfClass:[NSNumber class]] ? [self stringFromByteCount:[o longLongValue]] : nil; }
- (NSString *)stringFromByteCount:(long long)n {
  static NSString *const names[] = {@"byte", @"kilobyte", @"megabyte", @"gigabyte", @"terabyte", @"petabyte"}; NSLocale *l = [NSLocale currentLocale]; NSUInteger allowed = _allowedUnits ? _allowedUnits & 63 : 63; if (!allowed) allowed = 32;
  double step = _countStyle == NSByteCountFormatterCountStyleMemory || _countStyle == NSByteCountFormatterCountStyleBinary ? 1024 : 1000, size = fabs((double)n); int unit = 0; while (!(allowed >> unit & 1)) unit++;
  double v = size / pow(step, unit); for (int next = unit + 1; next < 6; next++) { if (!(allowed >> next & 1)) continue; int digits = !_adaptive ? 0 : unit < 2 ? 0 : unit == 2 ? 1 : 2; double p = pow(10, digits); if (round(v * p) / p < pow(step, next - unit)) break; v = size / pow(step, next); unit = next; }
  if (n < 0) v = -v;
  // Bytes and kilobytes are whole, megabytes have one digit, larger ones two.
  int digits = _adaptive ? unit < 2 ? 0 : unit == 2 ? 1 : 2 : unit ? MAX(0, 2 - (int)floor(log10(MAX(fabs(v), 1)))) : 0; NSString *precision = digits ? [@"." stringByPaddingToLength:(NSUInteger)digits + 1 withString:_zeroPadsFractionDigits ? @"0" : @"#" startingAtIndex:0] : @"precision-integer";
  if (!n && _allowsNonnumericFormatting && _includesCount && _includesUnit) { NSString *zero = bytes(l, 0, @"precision-integer", allowed & 2 ? @"kilobyte" : names[unit]); return english(l) ? [zero stringByReplacingOccurrencesOfString:@"0" withString:@"Zero"] : zero; }
  NSString *count = measured(l, v, [precision stringByAppendingString:@" rounding-mode-half-up"]), *whole = bytes(l, v, precision, names[unit]);
  NSString *r = _includesCount && _includesUnit ? whole : _includesCount ? count : _includesUnit ? [[whole stringByReplacingOccurrencesOfString:count withString:@""] stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]] : @"";
  if (_includesActualByteCount && unit && _includesCount && _includesUnit) r = [NSString stringWithFormat:@"%@ (%@)", r, bytes(l, (double)n, @"precision-integer", @"byte")];
  return r;
}
@end

@implementation NSDateComponentsFormatter
@synthesize unitsStyle = _unitsStyle, allowedUnits = _allowedUnits, zeroFormattingBehavior = _zeroFormattingBehavior, calendar = _calendar, referenceDate = _referenceDate, allowsFractionalUnits = _allowsFractionalUnits, collapsesLargestUnit = _collapsesLargestUnit, includesApproximationPhrase = _includesApproximationPhrase, includesTimeRemainingPhrase = _includesTimeRemainingPhrase, maximumUnitCount = _maximumUnitCount, formattingContext = _formattingContext;
static const struct { NSCalendarUnit unit; const char *name; double seconds; } spans[] = {{NSCalendarUnitYear, "year", 0}, {NSCalendarUnitMonth, "month", 0}, {NSCalendarUnitWeekOfMonth, "week", 604800}, {NSCalendarUnitDay, "day", 86400}, {NSCalendarUnitHour, "hour", 3600}, {NSCalendarUnitMinute, "minute", 60}, {NSCalendarUnitSecond, "second", 1}};
- (id)init { if ((self = [super init])) _zeroFormattingBehavior = NSDateComponentsFormatterZeroFormattingBehaviorDefault; return self; }
- (void)dealloc { [_calendar release]; [_referenceDate release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSDateComponentsFormatter *f = [[[self class] allocWithZone:z] init]; [f setCalendar:_calendar]; [f setReferenceDate:_referenceDate]; f->_unitsStyle = _unitsStyle; f->_allowedUnits = _allowedUnits; f->_zeroFormattingBehavior = _zeroFormattingBehavior; f->_maximumUnitCount = _maximumUnitCount; f->_collapsesLargestUnit = _collapsesLargestUnit; f->_allowsFractionalUnits = _allowsFractionalUnits; return f; }
+ (NSString *)localizedStringFromDateComponents:(NSDateComponents *)c unitsStyle:(NSDateComponentsFormatterUnitsStyle)s { NSDateComponentsFormatter *f = [[[self alloc] init] autorelease]; [f setUnitsStyle:s]; return [f stringFromDateComponents:c]; }
- (NSString *)stringForObjectValue:(id)o { return [o isKindOfClass:[NSDateComponents class]] ? [self stringFromDateComponents:o] : nil; }
- (NSCalendar *)_calendar { return _calendar ? _calendar : [NSCalendar currentCalendar]; }
- (NSCalendarUnit)_units { return _allowedUnits ? _allowedUnits : NSCalendarUnitYear | NSCalendarUnitMonth | NSCalendarUnitDay | NSCalendarUnitHour | NSCalendarUnitMinute | NSCalendarUnitSecond; }
- (NSString *)stringFromTimeInterval:(NSTimeInterval)t { if (!isfinite(t)) return nil; NSDate *a = _referenceDate ? _referenceDate : [NSDate dateWithTimeIntervalSinceReferenceDate:0]; return [self stringFromDate:a toDate:[a dateByAddingTimeInterval:t]]; }
- (NSString *)stringFromDate:(NSDate *)a toDate:(NSDate *)b {
  NSCalendarUnit u = [self _units]; b = [NSDate dateWithTimeIntervalSinceReferenceDate:round([b timeIntervalSinceReferenceDate])]; a = [NSDate dateWithTimeIntervalSinceReferenceDate:round([a timeIntervalSinceReferenceDate])];
  return [self stringFromDateComponents:[[self _calendar] components:u fromDate:a toDate:b options:0]];
}
- (NSString *)stringFromDateComponents:(NSDateComponents *)c {
  NSCalendarUnit u = [self _units]; NSInteger v[7]; int used[7], n = 0; BOOL minus = NO; NSUInteger z = _zeroFormattingBehavior; BOOL clock = _unitsStyle == NSDateComponentsFormatterUnitsStylePositional;
  for (int i = 0; i < 7; i++) { if (!(u & spans[i].unit)) continue; v[i] = [c valueForComponent:spans[i].unit]; if (v[i] == NSDateComponentUndefined) v[i] = 0; if (v[i] < 0) { minus = YES; v[i] = -v[i]; } used[n++] = i; }
  if (!n) return nil;
  if (z == NSDateComponentsFormatterZeroFormattingBehaviorDefault) z = clock ? NSDateComponentsFormatterZeroFormattingBehaviorDropLeading | NSDateComponentsFormatterZeroFormattingBehaviorPad : NSDateComponentsFormatterZeroFormattingBehaviorDropAll;
  int first = 0, last = n - 1;
  if (z & NSDateComponentsFormatterZeroFormattingBehaviorDropLeading) while (first < last && !v[used[first]]) first++;
  if (_maximumUnitCount > 0 && last - first + 1 > _maximumUnitCount) {
    // What is left out rounds the last unit that stays.
    int stay = first + (int)_maximumUnitCount - 1; double rest = 0; for (int i = stay + 1; i <= last; i++) rest += (double)v[used[i]] * spans[used[i]].seconds;
    if (spans[used[stay]].seconds && rest * 2 >= spans[used[stay]].seconds) { v[used[stay]]++; for (int i = stay; i > 0 && spans[used[i - 1]].seconds && (double)v[used[i]] * spans[used[i]].seconds >= spans[used[i - 1]].seconds; i--) { v[used[i]] = 0; v[used[i - 1]]++; if (i == first) { first--; stay--; } } }
    last = MAX(first, stay);
  }
  if (_collapsesLargestUnit && first < last && v[used[first]] == 1 && spans[used[first]].seconds) { v[used[first + 1]] += (NSInteger)(spans[used[first]].seconds / spans[used[first + 1]].seconds); first++; }
  // On a clock seconds alone still show their minutes.
  if (clock && first == last && first > 0 && used[first] >= 5 && z & NSDateComponentsFormatterZeroFormattingBehaviorPad) first--;
  if (z & NSDateComponentsFormatterZeroFormattingBehaviorDropTrailing) while (last > first && !v[used[last]]) last--;
  NSLocale *l = [[self _calendar] locale]; if (![[l localeIdentifier] length]) l = [NSLocale currentLocale]; NSMutableArray *parts = [NSMutableArray array]; NSMutableString *time = [NSMutableString string];
  static const char *const widths[] = {"narrow", "narrow", "short", "full-name", "full-name", "short"}; const char *width = widths[MIN((NSUInteger)_unitsStyle, 5ul)];
  for (int i = first; i <= last; i++) {
    int k = used[i]; if (z & NSDateComponentsFormatterZeroFormattingBehaviorDropMiddle && i > first && i < last && !v[k]) continue;
    if (clock && k >= 4) { [time appendString:[time length] ? @":" : @""]; [time appendFormat:[time length] || (z == NSDateComponentsFormatterZeroFormattingBehaviorPad) ? @"%02ld" : @"%ld", (long)v[k]]; continue; }
    // Other languages need the gender of the unit, so they keep the digits.
    if (_unitsStyle == NSDateComponentsFormatterUnitsStyleSpellOut && english(l)) {
      NSNumberFormatter *f = [[[NSNumberFormatter alloc] init] autorelease]; [f setLocale:l]; [f setNumberStyle:NSNumberFormatterSpellOutStyle]; NSString *digits = measured(l, (double)v[k], @"precision-integer"), *s = measured(l, (double)v[k], [NSString stringWithFormat:@"precision-integer unit/%s unit-width-full-name", spans[k].name]); [parts addObject:[s stringByReplacingOccurrencesOfString:digits withString:[f stringFromNumber:[NSNumber numberWithInteger:v[k]]]]]; continue;
    }
    NSString *s = measured(l, (double)v[k], [NSString stringWithFormat:@"precision-integer unit/%s unit-width-%s", spans[k].name, width]); if (_unitsStyle == NSDateComponentsFormatterUnitsStyleBrief) s = [s stringByReplacingOccurrencesOfString:@" " withString:@""]; if (s) [parts addObject:s];
  }
  if ([time length]) [parts addObject:time];
  NSString *r = [parts componentsJoinedByString:clock || _unitsStyle == NSDateComponentsFormatterUnitsStyleAbbreviated || _unitsStyle == NSDateComponentsFormatterUnitsStyleBrief ? @" " : @", "]; return minus ? [@"-" stringByAppendingString:r] : r;
}
@end
