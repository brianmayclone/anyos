// NSURL, NSLocale and NSTimeZone. All three rest on the types of CoreFoundation.
#import "private.h"
#include "coding.h"
#include <sys/stat.h>
#include <unistd.h>
#define AUTO(o) [(id)(o) autorelease]

// ---- NSURL

// A subclass of a program holds the CF object, `__NSCFURL` is one.
@interface NSURL () { CFURLRef _url; }
- (id)_initWithCF:(CFURLRef)u;
- (CFURLRef)_cfurl;
@end
@interface __NSCFURL : NSURL
@end
@interface MXEPlaceholderURL : NSURL
@end

static BOOL is_folder(NSString *path, NSURL *base) {
  if ([path hasSuffix:@"/"]) return YES;
  if (base && ![path hasPrefix:@"/"]) path = [[base path] stringByAppendingPathComponent:path];
  struct stat s; const char *p = [path fileSystemRepresentation];
  return p && !stat(p, &s) && S_ISDIR(s.st_mode);
}

@implementation NSURL
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSURL class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderURL class], 0); return p; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)_initWithCF:(CFURLRef)u { if (!u) { [self release]; return nil; } if ((self = [super init])) _url = u; else CFRelease(u); return self; }
- (CFURLRef)_cfurl { return _url; }
- (void)dealloc { if (_url) CFRelease(_url); [super dealloc]; }
- (id)init { return [self initWithString:@""]; }
- (id)initWithCoder:(NSCoder *)c { NSURL *b = DECODE(c, NSURL, @"NS.base"); NSString *s = DECODE(c, NSString, @"NS.relative"); return [self initWithString:s ? s : @"" relativeToURL:b]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self baseURL] forKey:@"NS.base"]; [c encodeObject:[self relativeString] forKey:@"NS.relative"]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFURLGetTypeID(); }
- (Class)classForCoder { return [NSURL class]; }
- (id)initWithString:(NSString *)s { return [self initWithString:s relativeToURL:nil]; }
- (id)initWithString:(NSString *)s relativeToURL:(NSURL *)base {
  CHECK_NIL(s);
  // CF makes no URL of an empty text, Foundation does.
  CFURLRef u = [s length] ? CFURLCreateWithString(DEFAULT, (CFStringRef)s, (CFURLRef)base) : CFURLCreateWithBytes(DEFAULT, (const UInt8 *)"", 0, kCFStringEncodingUTF8, (CFURLRef)base);
  return [self _initWithCF:u];
}
+ (id)URLWithString:(NSString *)s { return s ? [[[self alloc] initWithString:s] autorelease] : nil; }
+ (id)URLWithString:(NSString *)s relativeToURL:(NSURL *)b { return s ? [[[self alloc] initWithString:s relativeToURL:b] autorelease] : nil; }
- (id)initFileURLWithPath:(NSString *)p { return [self initFileURLWithPath:p isDirectory:is_folder(p, nil) relativeToURL:nil]; }
- (id)initFileURLWithPath:(NSString *)p isDirectory:(BOOL)d { return [self initFileURLWithPath:p isDirectory:d relativeToURL:nil]; }
- (id)initFileURLWithPath:(NSString *)p relativeToURL:(NSURL *)b { return [self initFileURLWithPath:p isDirectory:is_folder(p, b) relativeToURL:b]; }
- (id)initFileURLWithPath:(NSString *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)b {
  if (!p) _MXERaise(NSInvalidArgumentException, @"*** -[NSURL initFileURLWithPath:]: nil string parameter");
  return [self _initWithCF:CFURLCreateWithFileSystemPathRelativeToBase(DEFAULT, (CFStringRef)([p length] ? p : @"./"), kCFURLPOSIXPathStyle, d, (CFURLRef)b)];
}
- (id)initFileURLWithFileSystemRepresentation:(const char *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)b { return [self _initWithCF:CFURLCreateFromFileSystemRepresentationRelativeToBase(DEFAULT, (const UInt8 *)p, (CFIndex)strlen(p), d, (CFURLRef)b)]; }
+ (NSURL *)fileURLWithPath:(NSString *)p { return [[[self alloc] initFileURLWithPath:p] autorelease]; }
+ (NSURL *)fileURLWithPath:(NSString *)p isDirectory:(BOOL)d { return [[[self alloc] initFileURLWithPath:p isDirectory:d] autorelease]; }
+ (NSURL *)fileURLWithPath:(NSString *)p relativeToURL:(NSURL *)b { return [[[self alloc] initFileURLWithPath:p relativeToURL:b] autorelease]; }
+ (NSURL *)fileURLWithPath:(NSString *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)b { return [[[self alloc] initFileURLWithPath:p isDirectory:d relativeToURL:b] autorelease]; }
+ (NSURL *)fileURLWithFileSystemRepresentation:(const char *)p isDirectory:(BOOL)d relativeToURL:(NSURL *)b { return [[[self alloc] initFileURLWithFileSystemRepresentation:p isDirectory:d relativeToURL:b] autorelease]; }
+ (NSURL *)fileURLWithPathComponents:(NSArray *)c { return [self fileURLWithPath:[NSString pathWithComponents:c]]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSURL class]] && _CFNonObjCEqual([self _cfurl], [(NSURL *)o _cfurl])); }
- (NSUInteger)hash { return _CFNonObjCHash([self _cfurl]); }
- (NSString *)description { NSURL *b = [self baseURL]; return b ? [NSString stringWithFormat:@"%@ -- %@", [self relativeString], b] : [self relativeString]; }

- (NSURL *)absoluteURL { return [self baseURL] ? AUTO(CFURLCopyAbsoluteURL([self _cfurl])) : self; }
- (NSURL *)baseURL { return (NSURL *)CFURLGetBaseURL([self _cfurl]); }
- (NSString *)absoluteString { return [[self absoluteURL] relativeString]; }
- (NSString *)relativeString { return (NSString *)CFURLGetString([self _cfurl]); }
// The parts are those of the absolute address.
#define FULL [[self absoluteURL] _cfurl]
- (NSString *)scheme { return AUTO(CFURLCopyScheme(FULL)); }
- (NSString *)resourceSpecifier { return AUTO(CFURLCopyResourceSpecifier([self _cfurl])); }
- (NSString *)host { return AUTO(CFURLCopyHostName(FULL)); }
- (NSString *)user { return AUTO(CFURLCopyUserName(FULL)); }
- (NSString *)password { return AUTO(CFURLCopyPassword(FULL)); }
- (NSNumber *)port { SInt32 p = CFURLGetPortNumber(FULL); return p < 0 ? nil : [NSNumber numberWithInt:p]; }
- (NSString *)query { return AUTO(CFURLCopyQueryString(FULL, NULL)); }
- (NSString *)fragment { return AUTO(CFURLCopyFragment(FULL, NULL)); }
static NSString *path_of(CFURLRef u) { return CFURLCanBeDecomposed(u) ? AUTO(CFURLCopyFileSystemPath(u, kCFURLPOSIXPathStyle)) : nil; }
- (NSString *)path { NSString *p = path_of(FULL); return p || !CFURLCanBeDecomposed(FULL) ? p : @""; }
- (NSString *)relativePath { return path_of([self _cfurl]); }
- (BOOL)isFileURL { return [[self scheme] caseInsensitiveCompare:@"file"] == NSOrderedSame && [self scheme]; }
- (BOOL)hasDirectoryPath { return CFURLHasDirectoryPath([self _cfurl]); }
- (BOOL)isFileReferenceURL { return NO; }
- (NSURL *)fileReferenceURL { return nil; }
- (NSURL *)filePathURL { return [self isFileURL] ? self : nil; }
- (BOOL)getFileSystemRepresentation:(char *)b maxLength:(NSUInteger)n { return CFURLGetFileSystemRepresentation([self _cfurl], true, (UInt8 *)b, (CFIndex)n); }
- (const char *)fileSystemRepresentation {
  NSMutableData *d = [NSMutableData dataWithLength:4096];
  if (![self getFileSystemRepresentation:[d mutableBytes] maxLength:[d length]]) _MXERaise(NSInvalidArgumentException, @"*** -[NSURL fileSystemRepresentation]: no path for %@", self);
  return [d bytes];
}
- (BOOL)checkResourceIsReachableAndReturnError:(NSError **)e {
  char p[4096]; struct stat s;
  if ([self isFileURL] && [self getFileSystemRepresentation:p maxLength:sizeof p] && !lstat(p, &s)) return YES;
  if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:[self isFileURL] ? 260 : 262 userInfo:[NSDictionary dictionaryWithObject:self forKey:NSURLErrorKey]];
  return NO;
}
- (NSArray *)pathComponents { return [[self path] pathComponents]; }
- (NSString *)lastPathComponent { return [[self path] lastPathComponent]; }
- (NSString *)pathExtension { return [[self path] pathExtension]; }
- (NSURL *)URLByAppendingPathComponent:(NSString *)c {
  CHECK_NIL(c); BOOL d = [c hasSuffix:@"/"];
  if (!d && [self isFileURL]) d = is_folder([[self path] stringByAppendingPathComponent:c], nil);
  return [self URLByAppendingPathComponent:c isDirectory:d];
}
- (NSURL *)URLByAppendingPathComponent:(NSString *)c isDirectory:(BOOL)d {
  CHECK_NIL(c); while ([c length] > 1 && [c hasSuffix:@"/"]) c = [c substringToIndex:[c length] - 1];
  while ([c hasPrefix:@"/"]) c = [c substringFromIndex:1];
  return AUTO(CFURLCreateCopyAppendingPathComponent(DEFAULT, [self _cfurl], (CFStringRef)c, d));
}
- (NSURL *)URLByAppendingPathExtension:(NSString *)e { CHECK_NIL(e); return [e length] ? AUTO(CFURLCreateCopyAppendingPathExtension(DEFAULT, [self _cfurl], (CFStringRef)e)) : self; }
- (NSURL *)URLByDeletingLastPathComponent { return AUTO(CFURLCreateCopyDeletingLastPathComponent(DEFAULT, [self _cfurl])); }
- (NSURL *)URLByDeletingPathExtension { return AUTO(CFURLCreateCopyDeletingPathExtension(DEFAULT, [self _cfurl])); }
static NSURL *with_path(NSURL *u, NSString *p) { return [p isEqualToString:[u path]] ? u : [NSURL fileURLWithPath:p isDirectory:[u hasDirectoryPath]]; }
- (NSURL *)URLByStandardizingPath { return [self isFileURL] ? with_path(self, [[self path] stringByStandardizingPath]) : self; }
// Alias files of the Finder are not known, so a file stands for itself.
+ (NSURL *)URLByResolvingAliasFileAtURL:(NSURL *)u options:(NSUInteger)o error:(NSError **)e { return [u checkResourceIsReachableAndReturnError:e] ? [u URLByResolvingSymlinksInPath] : nil; }
- (NSURL *)URLByResolvingSymlinksInPath { return [self isFileURL] ? with_path(self, [[self path] stringByResolvingSymlinksInPath]) : self; }
// Removes `.` and `..` from the path.
- (NSURL *)standardizedURL {
  CFURLRef full = [[self absoluteURL] _cfurl]; if (!CFURLCanBeDecomposed(full)) return self;
  CFRange r = CFURLGetByteRangeForComponent(full, kCFURLComponentPath, NULL); if (r.location == kCFNotFound || !r.length) return self;
  NSString *s = (NSString *)CFURLGetString(full); NSArray *parts = [[s substringWithRange:ns_range(r)] componentsSeparatedByString:@"/"]; NSMutableArray *kept = [NSMutableArray array];
  for (NSUInteger i = 0, n = [parts count]; i < n; i++) {
    NSString *p = [parts objectAtIndex:i]; BOOL up = [p isEqualToString:@".."];
    if (!up && ![p isEqualToString:@"."]) { [kept addObject:p]; continue; }
    if (up && [kept count] > 1) [kept removeLastObject];
    if (i + 1 == n) [kept addObject:@""];
  }
  return [kept isEqualToArray:parts] ? self : [NSURL URLWithString:[s stringByReplacingCharactersInRange:ns_range(r) withString:[kept componentsJoinedByString:@"/"]]];
}
@end
@implementation MXEPlaceholderURL
PLACEHOLDER_OBJECT
- (id)_initWithCF:(CFURLRef)u { return (id)u; }
@end
@implementation __NSCFURL
CF_OBJECT
- (CFURLRef)_cfurl { return (CFURLRef)self; }
@end

// ---- NSLocale

@interface __NSCFLocale : NSLocale
@end
@interface MXEPlaceholderLocale : NSLocale
@end
#define KEY(name) NSString *const NSLocale##name
KEY(Identifier) = @"kCFLocaleIdentifierKey"; KEY(LanguageCode) = @"kCFLocaleLanguageCodeKey"; KEY(CountryCode) = @"kCFLocaleCountryCodeKey"; KEY(ScriptCode) = @"kCFLocaleScriptCodeKey"; KEY(VariantCode) = @"kCFLocaleVariantCodeKey";
KEY(ExemplarCharacterSet) = @"kCFLocaleExemplarCharacterSetKey"; KEY(Calendar) = @"kCFLocaleCalendarKey"; KEY(CollationIdentifier) = @"collation"; KEY(UsesMetricSystem) = @"kCFLocaleUsesMetricSystemKey";
KEY(MeasurementSystem) = @"kCFLocaleMeasurementSystemKey"; KEY(DecimalSeparator) = @"kCFLocaleDecimalSeparatorKey"; KEY(GroupingSeparator) = @"kCFLocaleGroupingSeparatorKey"; KEY(CurrencySymbol) = @"kCFLocaleCurrencySymbolKey";
KEY(CurrencyCode) = @"currency"; KEY(CollatorIdentifier) = @"kCFLocaleCollatorIdentifierKey"; KEY(QuotationBeginDelimiterKey) = @"kCFLocaleQuotationBeginDelimiterKey"; KEY(QuotationEndDelimiterKey) = @"kCFLocaleQuotationEndDelimiterKey";
KEY(AlternateQuotationBeginDelimiterKey) = @"kCFLocaleAlternateQuotationBeginDelimiterKey"; KEY(AlternateQuotationEndDelimiterKey) = @"kCFLocaleAlternateQuotationEndDelimiterKey";
NSString *const NSCurrentLocaleDidChangeNotification = @"kCFLocaleCurrentLocaleDidChangeNotification", *const NSSystemTimeZoneDidChangeNotification = @"NSSystemTimeZoneDidChangeNotification";

@implementation NSLocale
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSLocale class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderLocale class], 0); return p; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithLocaleIdentifier:(NSString *)s { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { NSString *s = DECODE(c, NSString, @"NS.identifier"); return [self initWithLocaleIdentifier:s ? s : @""]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self localeIdentifier] forKey:@"NS.identifier"]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFLocaleGetTypeID(); }
- (Class)classForCoder { return [NSLocale class]; }
- (id)objectForKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (NSString *)displayNameForKey:(NSString *)k value:(id)v { return nil; }
- (NSString *)_copyDisplayNameForKey:(id)k value:(id)v { return [[self displayNameForKey:k value:v] retain]; }
- (NSDictionary *)_prefs { return nil; }
- (BOOL)_doesNotRequireSpecialCaseHandling { return NO; }
- (void)_setDoesNotRequireSpecialCaseHandling {}
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSLocale class]] && [[self localeIdentifier] isEqualToString:[o localeIdentifier]]); }
- (NSUInteger)hash { return [[self localeIdentifier] hash]; }
@end
@implementation MXEPlaceholderLocale
PLACEHOLDER_OBJECT
- (id)initWithLocaleIdentifier:(NSString *)s { CHECK_NIL(s); return (id)CFLocaleCreate(DEFAULT, (CFStringRef)s); }
@end
@implementation __NSCFLocale
CF_OBJECT
- (id)objectForKey:(NSString *)k { return k ? (id)CFLocaleGetValue((CFLocaleRef)self, (CFStringRef)k) : nil; }
- (NSString *)displayNameForKey:(NSString *)k value:(id)v { return k && v ? AUTO(CFLocaleCopyDisplayNameForPropertyValue((CFLocaleRef)self, (CFStringRef)k, (CFStringRef)v)) : nil; }
- (NSString *)localeIdentifier { return (NSString *)CFLocaleGetIdentifier((CFLocaleRef)self); }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSLocale class]] && ([o class] == [self class] ? _CFNonObjCEqual((CFTypeRef)self, (CFTypeRef)o) : [super isEqual:o])); }
@end
@implementation NSLocale (NSExtendedLocale)
#define VALUE(name, key) - (NSString *)name { return [self objectForKey:key]; }
VALUE(localeIdentifier, NSLocaleIdentifier) VALUE(languageCode, NSLocaleLanguageCode) VALUE(countryCode, NSLocaleCountryCode) VALUE(regionCode, NSLocaleCountryCode) VALUE(scriptCode, NSLocaleScriptCode) VALUE(variantCode, NSLocaleVariantCode)
VALUE(collationIdentifier, NSLocaleCollationIdentifier) VALUE(collatorIdentifier, NSLocaleCollatorIdentifier) VALUE(decimalSeparator, NSLocaleDecimalSeparator) VALUE(groupingSeparator, NSLocaleGroupingSeparator)
VALUE(currencySymbol, NSLocaleCurrencySymbol) VALUE(currencyCode, NSLocaleCurrencyCode) VALUE(calendarIdentifier, @"calendar") VALUE(quotationBeginDelimiter, NSLocaleQuotationBeginDelimiterKey) VALUE(quotationEndDelimiter, NSLocaleQuotationEndDelimiterKey)
- (BOOL)usesMetricSystem { return [[self objectForKey:NSLocaleUsesMetricSystem] boolValue]; }
- (NSString *)localizedStringForLocaleIdentifier:(NSString *)s { return [self displayNameForKey:NSLocaleIdentifier value:s]; }
- (NSString *)localizedStringForLanguageCode:(NSString *)s { return [self displayNameForKey:NSLocaleLanguageCode value:s]; }
- (NSString *)localizedStringForCountryCode:(NSString *)s { return [self displayNameForKey:NSLocaleCountryCode value:s]; }
- (NSString *)localizedStringForCurrencyCode:(NSString *)s { return [self displayNameForKey:NSLocaleCurrencyCode value:s]; }
+ (NSLocale *)currentLocale { return AUTO(CFLocaleCopyCurrent()); }
+ (NSLocale *)autoupdatingCurrentLocale { return [self currentLocale]; }
+ (NSLocale *)systemLocale { return (NSLocale *)CFLocaleGetSystem(); }
+ (id)localeWithLocaleIdentifier:(NSString *)s { return [[[self alloc] initWithLocaleIdentifier:s] autorelease]; }
+ (NSArray *)availableLocaleIdentifiers { return AUTO(CFLocaleCopyAvailableLocaleIdentifiers()); }
+ (NSArray *)ISOLanguageCodes { return AUTO(CFLocaleCopyISOLanguageCodes()); }
+ (NSArray *)ISOCountryCodes { return AUTO(CFLocaleCopyISOCountryCodes()); }
+ (NSArray *)ISOCurrencyCodes { return AUTO(CFLocaleCopyISOCurrencyCodes()); }
+ (NSArray *)commonISOCurrencyCodes { return AUTO(CFLocaleCopyCommonISOCurrencyCodes()); }
+ (NSArray *)preferredLanguages { return AUTO(CFLocaleCopyPreferredLanguages()); }
+ (NSDictionary *)componentsFromLocaleIdentifier:(NSString *)s { return AUTO(CFLocaleCreateComponentsFromLocaleIdentifier(DEFAULT, (CFStringRef)s)); }
+ (NSString *)localeIdentifierFromComponents:(NSDictionary *)d { return AUTO(CFLocaleCreateLocaleIdentifierFromComponents(DEFAULT, (CFDictionaryRef)d)); }
+ (NSString *)canonicalLocaleIdentifierFromString:(NSString *)s { return AUTO(CFLocaleCreateCanonicalLocaleIdentifierFromString(DEFAULT, (CFStringRef)s)); }
+ (NSString *)canonicalLanguageIdentifierFromString:(NSString *)s { return AUTO(CFLocaleCreateCanonicalLanguageIdentifierFromString(DEFAULT, (CFStringRef)s)); }
+ (NSLocaleLanguageDirection)characterDirectionForLanguage:(NSString *)s { return (NSLocaleLanguageDirection)CFLocaleGetLanguageCharacterDirection((CFStringRef)s); }
+ (NSLocaleLanguageDirection)lineDirectionForLanguage:(NSString *)s { return (NSLocaleLanguageDirection)CFLocaleGetLanguageLineDirection((CFStringRef)s); }
@end

// ---- NSTimeZone

@interface __NSCFTimeZone : NSTimeZone
@end
@interface MXEPlaceholderTimeZone : NSTimeZone
@end
static double at(NSDate *d) { return d ? [d timeIntervalSinceReferenceDate] : CFAbsoluteTimeGetCurrent(); }
@implementation NSTimeZone
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSTimeZone class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderTimeZone class], 0); return p; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { NSString *s = DECODE(c, NSString, @"NS.name"); NSData *d = DECODE(c, NSData, @"NS.data"); return d ? [self initWithName:s ? s : @"GMT" data:d] : [self initWithName:s ? s : @"GMT"]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self name] forKey:@"NS.name"]; [c encodeObject:[self data] forKey:@"NS.data"]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFTimeZoneGetTypeID(); }
- (Class)classForCoder { return [NSTimeZone class]; }
- (NSString *)name { _MXEAbstract(self, _cmd); }
- (NSData *)data { _MXEAbstract(self, _cmd); }
- (NSInteger)secondsFromGMTForDate:(NSDate *)d { _MXEAbstract(self, _cmd); }
- (NSString *)abbreviationForDate:(NSDate *)d { _MXEAbstract(self, _cmd); }
- (BOOL)isDaylightSavingTimeForDate:(NSDate *)d { _MXEAbstract(self, _cmd); }
- (NSTimeInterval)daylightSavingTimeOffsetForDate:(NSDate *)d { return [self isDaylightSavingTimeForDate:d] ? 3600 : 0; }
- (NSDate *)nextDaylightSavingTimeTransitionAfterDate:(NSDate *)d { return nil; }
- (double)_daylightSavingTimeOffsetForAbsoluteTime:(double)t { return [self daylightSavingTimeOffsetForDate:[NSDate dateWithTimeIntervalSinceReferenceDate:t]]; }
- (double)_nextDaylightSavingTimeTransitionAfterAbsoluteTime:(double)t { return [[self nextDaylightSavingTimeTransitionAfterDate:[NSDate dateWithTimeIntervalSinceReferenceDate:t]] timeIntervalSinceReferenceDate]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSTimeZone class]] && [self isEqualToTimeZone:o]); }
- (NSUInteger)hash { return [[self name] hash]; }
- (NSString *)description { return [NSString stringWithFormat:@"%@ (%@) offset %ld%s", [self name], [self abbreviation], (long)[self secondsFromGMT], [self isDaylightSavingTime] ? " (Daylight)" : ""]; }
@end
@implementation MXEPlaceholderTimeZone
PLACEHOLDER_OBJECT
- (id)initWithName:(NSString *)n { return n ? (id)CFTimeZoneCreateWithName(DEFAULT, (CFStringRef)n, false) : nil; }
- (id)initWithName:(NSString *)n data:(NSData *)d { return !n ? nil : d ? (id)CFTimeZoneCreate(DEFAULT, (CFStringRef)n, (CFDataRef)d) : [self initWithName:n]; }
@end
@implementation __NSCFTimeZone
CF_OBJECT
#define ZONE ((CFTimeZoneRef)self)
- (NSString *)name { return (NSString *)CFTimeZoneGetName(ZONE); }
- (NSData *)data { return (NSData *)CFTimeZoneGetData(ZONE); }
- (NSInteger)secondsFromGMTForDate:(NSDate *)d { return (NSInteger)CFTimeZoneGetSecondsFromGMT(ZONE, at(d)); }
- (NSString *)abbreviationForDate:(NSDate *)d { return AUTO(CFTimeZoneCopyAbbreviation(ZONE, at(d))); }
- (BOOL)isDaylightSavingTimeForDate:(NSDate *)d { return CFTimeZoneIsDaylightSavingTime(ZONE, at(d)); }
- (NSTimeInterval)daylightSavingTimeOffsetForDate:(NSDate *)d { return CFTimeZoneGetDaylightSavingTimeOffset(ZONE, at(d)); }
- (NSDate *)nextDaylightSavingTimeTransitionAfterDate:(NSDate *)d { double t = CFTimeZoneGetNextDaylightSavingTimeTransition(ZONE, at(d)); return t ? [NSDate dateWithTimeIntervalSinceReferenceDate:t] : nil; }
- (NSString *)localizedName:(NSTimeZoneNameStyle)s locale:(NSLocale *)l { return AUTO(CFTimeZoneCopyLocalizedName(ZONE, (CFTimeZoneNameStyle)s, (CFLocaleRef)(l ? l : [NSLocale systemLocale]))); }
@end
@implementation NSTimeZone (NSExtendedTimeZone)
- (id)initWithName:(NSString *)n { return [self initWithName:n data:nil]; }
- (id)initWithName:(NSString *)n data:(NSData *)d { return [super init]; }
+ (NSTimeZone *)systemTimeZone { return AUTO(CFTimeZoneCopySystem()); }
+ (void)resetSystemTimeZone { CFTimeZoneResetSystem(); }
+ (NSTimeZone *)defaultTimeZone { return AUTO(CFTimeZoneCopyDefault()); }
+ (void)setDefaultTimeZone:(NSTimeZone *)z { CFTimeZoneSetDefault((CFTimeZoneRef)z); }
+ (NSTimeZone *)localTimeZone { return [self defaultTimeZone]; }
+ (NSArray *)knownTimeZoneNames { return AUTO(CFTimeZoneCopyKnownNames()); }
+ (NSDictionary *)abbreviationDictionary { return AUTO(CFTimeZoneCopyAbbreviationDictionary()); }
+ (void)setAbbreviationDictionary:(NSDictionary *)d { CFTimeZoneSetAbbreviationDictionary((CFDictionaryRef)d); }
- (NSInteger)secondsFromGMT { return [self secondsFromGMTForDate:nil]; }
- (NSString *)abbreviation { return [self abbreviationForDate:nil]; }
- (BOOL)isDaylightSavingTime { return [self isDaylightSavingTimeForDate:nil]; }
- (NSTimeInterval)daylightSavingTimeOffset { return [self daylightSavingTimeOffsetForDate:nil]; }
- (NSDate *)nextDaylightSavingTimeTransition { return [self nextDaylightSavingTimeTransitionAfterDate:nil]; }
- (BOOL)isEqualToTimeZone:(NSTimeZone *)z { return z == self || (z && [[self name] isEqualToString:[z name]] && [[self data] isEqualToData:[z data]]); }
- (NSString *)localizedName:(NSTimeZoneNameStyle)s locale:(NSLocale *)l { return [self name]; }
+ (id)timeZoneWithName:(NSString *)n { return [[[self alloc] initWithName:n] autorelease]; }
+ (id)timeZoneWithName:(NSString *)n data:(NSData *)d { return [[[self alloc] initWithName:n data:d] autorelease]; }
+ (id)timeZoneForSecondsFromGMT:(NSInteger)s { return AUTO(CFTimeZoneCreateWithTimeIntervalFromGMT(DEFAULT, s)); }
+ (id)timeZoneWithAbbreviation:(NSString *)a { NSString *n = a ? [[self abbreviationDictionary] objectForKey:a] : nil; return n ? [self timeZoneWithName:n] : a ? AUTO(CFTimeZoneCreateWithName(DEFAULT, (CFStringRef)a, true)) : nil; }
@end
