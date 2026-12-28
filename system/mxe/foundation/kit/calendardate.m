// Dates that know their time zone and give their parts, for older programs.
#import "../private.h"

@interface NSCalendarDate : NSDate
@end
@implementation NSCalendarDate { NSTimeInterval _time; NSTimeZone *_zone; NSString *_form; }
- (id)_at:(NSTimeInterval)t zone:(NSTimeZone *)z form:(NSString *)f { _time = t; _zone = [z ? z : [NSTimeZone localTimeZone] retain]; _form = [f copy]; return self; }
- (id)initWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t { return (self = [super initWithTimeIntervalSinceReferenceDate:t]) ? [self _at:t zone:nil form:nil] : nil; }
- (void)dealloc { [_zone release]; [_form release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
+ (NSCalendarDate *)calendarDate { return [[[self alloc] init] autorelease]; }
+ (NSCalendarDate *)dateWithYear:(NSInteger)y month:(NSUInteger)m day:(NSUInteger)d hour:(NSUInteger)h minute:(NSUInteger)i second:(NSUInteger)s timeZone:(NSTimeZone *)z {
  NSCalendar *c = [[[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian] autorelease];
  if (z) [c setTimeZone:z];
  NSDateComponents *p = [[[NSDateComponents alloc] init] autorelease];
  [p setYear:y]; [p setMonth:(NSInteger)m]; [p setDay:(NSInteger)d]; [p setHour:(NSInteger)h]; [p setMinute:(NSInteger)i]; [p setSecond:(NSInteger)s];
  NSCalendarDate *n = [[[self alloc] initWithTimeIntervalSinceReferenceDate:[[c dateFromComponents:p] timeIntervalSinceReferenceDate]] autorelease];
  if (z) [n setTimeZone:z];
  return n;
}
- (NSTimeInterval)timeIntervalSinceReferenceDate { return _time; }
- (NSTimeZone *)timeZone { return _zone; }
- (void)setTimeZone:(NSTimeZone *)z { [_zone autorelease]; _zone = [z ? z : [NSTimeZone localTimeZone] retain]; }
- (NSString *)calendarFormat { return _form ? _form : @"%Y-%m-%d %H:%M:%S %z"; }
- (void)setCalendarFormat:(NSString *)f { [_form autorelease]; _form = [f copy]; }
- (NSInteger)_part:(NSCalendarUnit)u {
  NSCalendar *c = [[[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian] autorelease];
  [c setTimeZone:_zone];
  return [c component:u fromDate:self];
}
- (NSInteger)yearOfCommonEra { return [self _part:NSCalendarUnitYear]; }
- (NSInteger)monthOfYear { return [self _part:NSCalendarUnitMonth]; }
- (NSInteger)dayOfMonth { return [self _part:NSCalendarUnitDay]; }
- (NSInteger)dayOfWeek { return [self _part:NSCalendarUnitWeekday] - 1; }
- (NSInteger)hourOfDay { return [self _part:NSCalendarUnitHour]; }
- (NSInteger)minuteOfHour { return [self _part:NSCalendarUnitMinute]; }
- (NSInteger)secondOfMinute { return [self _part:NSCalendarUnitSecond]; }
- (NSString *)descriptionWithCalendarFormat:(NSString *)f {
  const time_t t = (time_t)floor(_time + NSTimeIntervalSince1970);
  struct tm p;
  const time_t shifted = t + [_zone secondsFromGMTForDate:self];
  gmtime_r(&shifted, &p);
  p.tm_gmtoff = [_zone secondsFromGMTForDate:self];
  char out[256];
  return strftime(out, sizeof out, [f UTF8String], &p) ? [NSString stringWithUTF8String:out] : @"";
}
- (NSString *)description { return [self descriptionWithCalendarFormat:[self calendarFormat]]; }
@end
@implementation NSDate (NSCalendarDates)
- (NSCalendarDate *)dateWithCalendarFormat:(NSString *)f timeZone:(NSTimeZone *)z {
  NSCalendarDate *d = [[[NSCalendarDate alloc] initWithTimeIntervalSinceReferenceDate:[self timeIntervalSinceReferenceDate]] autorelease];
  if (z) [d setTimeZone:z];
  if (f) [d setCalendarFormat:f];
  return d;
}
@end
