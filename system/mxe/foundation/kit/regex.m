// NSRegularExpression on the regular expressions of ICU.
#import "../private.h"
#include "../coding.h"
#import <Foundation/NSQueries.h>
#include <_foundation_unicode/uregex.h>

@interface NSRegularExpression (MXECompiled)
- (void *)_mxeCompiled;
@end
@implementation NSTextCheckingResult
+ (NSTextCheckingResult *)regularExpressionCheckingResultWithRanges:(NSRange *)r count:(NSUInteger)n regularExpression:(NSRegularExpression *)e {
  NSTextCheckingResult *t = [[[self alloc] init] autorelease]; t->_expression = [e retain]; t->_count = n; t->_ranges = malloc(MAX(n, 1) * sizeof(NSRange)); memcpy(t->_ranges, r, n * sizeof(NSRange)); return t;
}
- (void)dealloc { [_expression release]; free(_ranges); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSTextCheckingType)resultType { return NSTextCheckingTypeRegularExpression; }
- (NSRange)range { return _count ? _ranges[0] : NSMakeRange(NSNotFound, 0); }
- (NSUInteger)numberOfRanges { return _count; }
- (NSRegularExpression *)regularExpression { return _expression; }
- (NSRange)rangeAtIndex:(NSUInteger)i { if (i >= _count) OUT_OF_RANGE(i, _count); return _ranges[i]; }
- (NSRange)rangeWithName:(NSString *)n {
  UErrorCode e = U_ZERO_ERROR; const char *s = [n UTF8String]; int g = s ? uregex_groupNumberFromCName(*(URegularExpression **)[_expression _mxeCompiled], s, -1, &e) : 0;
  return U_SUCCESS(e) && g > 0 && (NSUInteger)g < _count ? _ranges[g] : NSMakeRange(NSNotFound, 0);
}
- (NSTextCheckingResult *)resultByAdjustingRangesWithOffset:(NSInteger)o { NSTextCheckingResult *t = [NSTextCheckingResult regularExpressionCheckingResultWithRanges:_ranges count:_count regularExpression:_expression]; for (NSUInteger i = 0; i < _count; i++) if (t->_ranges[i].location != NSNotFound) t->_ranges[i].location += (NSUInteger)o; return t; }
- (NSString *)description { return [NSString stringWithFormat:@"%@{%lu, %lu}", [super description], (unsigned long)[self range].location, (unsigned long)[self range].length]; }
@end

@implementation NSRegularExpression
+ (NSRegularExpression *)regularExpressionWithPattern:(NSString *)p options:(NSRegularExpressionOptions)o error:(NSError **)e { return [[[self alloc] initWithPattern:p options:o error:e] autorelease]; }
- (id)initWithPattern:(NSString *)p options:(NSRegularExpressionOptions)o error:(NSError **)e {
  CHECK_NIL(p); if (!(self = [super init])) return nil;
  static const uint32_t flags[] = {UREGEX_CASE_INSENSITIVE, UREGEX_COMMENTS, UREGEX_LITERAL, UREGEX_DOTALL, UREGEX_MULTILINE, UREGEX_UNIX_LINES, UREGEX_UWORD};
  _pattern = [p copy]; _options = o; uint32_t f = 0; for (int i = 0; i < 7; i++) if (o >> i & 1) f |= flags[i];
  NSUInteger n = [_pattern length]; UniChar *b = malloc(MAX(n, 1) * sizeof *b); [_pattern getCharacters:b range:NSMakeRange(0, n)]; UErrorCode bad = U_ZERO_ERROR; UParseError where;
  _compiled = uregex_open((const UChar *)b, (int32_t)n, f, &where, &bad); free(b);
  if (U_SUCCESS(bad)) return self;
  if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:2048 userInfo:[NSDictionary dictionaryWithObject:p forKey:@"NSInvalidValue"]];
  _compiled = NULL; [self release]; return nil;
}
- (id)init { return [self initWithPattern:@"" options:0 error:NULL]; }
- (void)dealloc { if (_compiled) uregex_close(_compiled); [_pattern release]; [super dealloc]; }
- (void *)_mxeCompiled { return &_compiled; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { NSString *p = DECODE(c, NSString, @"NSPattern"); return [self initWithPattern:p ? p : @"" options:(NSUInteger)[c decodeIntegerForKey:@"NSOptions"] error:NULL]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_pattern forKey:@"NSPattern"]; [c encodeInteger:(NSInteger)_options forKey:@"NSOptions"]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSRegularExpression class]] && [[o pattern] isEqual:_pattern] && [o options] == _options); }
- (NSUInteger)hash { return [_pattern hash]; }
- (NSString *)description { return [NSString stringWithFormat:@"%@ %@ 0x%lx", [super description], _pattern, (unsigned long)_options]; }
- (NSString *)pattern { return _pattern; }
- (NSRegularExpressionOptions)options { return _options; }
- (NSUInteger)numberOfCaptureGroups { UErrorCode e = U_ZERO_ERROR; return (NSUInteger)uregex_groupCount(_compiled, &e); }
static NSString *escape(NSString *s, const char *special) { NSMutableString *r = [NSMutableString string]; for (NSUInteger i = 0; i < [s length]; i++) { unichar c = [s characterAtIndex:i]; if (c < 128 && strchr(special, c) && c) [r appendString:@"\\"]; [r appendFormat:@"%C", c]; } return r; }
+ (NSString *)escapedPatternForString:(NSString *)s { return escape(s, "\\*?+[(){}^$|./#-]"); }
+ (NSString *)escapedTemplateForString:(NSString *)s { return escape(s, "\\$"); }

- (void)enumerateMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r usingBlock:(void (^)(NSTextCheckingResult *, NSMatchingFlags, BOOL *))b {
  CHECK_NIL(s); CHECK_RANGE(r, [s length]);
  // A clone for each search: several threads may use the expression.
  UErrorCode e = U_ZERO_ERROR; URegularExpression *x = uregex_clone(_compiled, &e); if (U_FAILURE(e)) return;
  NSUInteger n = [s length]; UniChar *text = malloc(MAX(n, 1) * sizeof *text); [s getCharacters:text range:NSMakeRange(0, n)]; NSUInteger groups = [self numberOfCaptureGroups] + 1; NSRange *found = malloc(groups * sizeof *found);
  @try {
    uregex_setText(x, (const UChar *)text, (int32_t)n, &e); uregex_useAnchoringBounds(x, !(o & NSMatchingWithoutAnchoringBounds), &e); uregex_useTransparentBounds(x, !!(o & NSMatchingWithTransparentBounds), &e); uregex_setRegion(x, (int32_t)r.location, (int32_t)NSMaxRange(r), &e);
    BOOL stop = NO; NSUInteger next = r.location;
    while (!stop && U_SUCCESS(e) && (o & NSMatchingAnchored ? uregex_lookingAt(x, -1, &e) : uregex_findNext(x, &e)) && U_SUCCESS(e)) {
      for (NSUInteger i = 0; i < groups; i++) { int32_t a = uregex_start(x, (int32_t)i, &e), z = uregex_end(x, (int32_t)i, &e); found[i] = a < 0 ? NSMakeRange(NSNotFound, 0) : NSMakeRange((NSUInteger)a, (NSUInteger)(z - a)); }
      @autoreleasepool { b([NSTextCheckingResult regularExpressionCheckingResultWithRanges:found count:groups regularExpression:self], 0, &stop); }
      if (o & NSMatchingAnchored) { if (!found[0].length || (next = NSMaxRange(found[0])) >= NSMaxRange(r)) break; uregex_setRegion(x, (int32_t)next, (int32_t)NSMaxRange(r), &e); }
    }
    if (!stop && o & NSMatchingReportCompletion) b(nil, NSMatchingCompleted, &stop);
  } @finally { uregex_close(x); free(text); free(found); }
}
- (NSArray *)matchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r { NSMutableArray *a = [NSMutableArray array]; [self enumerateMatchesInString:s options:o & ~3ul range:r usingBlock:^(NSTextCheckingResult *m, NSMatchingFlags f, BOOL *stop) { [a addObject:m]; }]; return a; }
- (NSUInteger)numberOfMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r { __block NSUInteger n = 0; [self enumerateMatchesInString:s options:o & ~3ul range:r usingBlock:^(NSTextCheckingResult *m, NSMatchingFlags f, BOOL *stop) { n++; }]; return n; }
- (NSTextCheckingResult *)firstMatchInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r { __block id first = nil; [self enumerateMatchesInString:s options:o & ~3ul range:r usingBlock:^(NSTextCheckingResult *m, NSMatchingFlags f, BOOL *stop) { first = [m retain]; *stop = YES; }]; return [first autorelease]; }
- (NSRange)rangeOfFirstMatchInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r { NSTextCheckingResult *m = [self firstMatchInString:s options:o range:r]; return m ? [m range] : NSMakeRange(NSNotFound, 0); }
- (NSString *)replacementStringForResult:(NSTextCheckingResult *)m inString:(NSString *)s offset:(NSInteger)o template:(NSString *)t {
  NSMutableString *r = [NSMutableString string]; NSUInteger n = [t length], groups = [m numberOfRanges];
  for (NSUInteger i = 0; i < n; i++) {
    unichar c = [t characterAtIndex:i];
    if (c == '\\' && i + 1 < n) c = [t characterAtIndex:++i];
    else if (c == '$' && i + 1 < n && [t characterAtIndex:i + 1] >= '0' && [t characterAtIndex:i + 1] <= '9') {
      NSUInteger g = [t characterAtIndex:++i] - '0'; while (i + 1 < n) { unichar d = [t characterAtIndex:i + 1]; if (d < '0' || d > '9' || g * 10 + d - '0' >= groups) break; g = g * 10 + d - '0'; i++; }
      if (g < groups) { NSRange x = [m rangeAtIndex:g]; if (x.location != NSNotFound) [r appendString:[s substringWithRange:NSMakeRange(x.location + (NSUInteger)o, x.length)]]; }
      continue;
    }
    [r appendFormat:@"%C", c];
  }
  return r;
}
- (NSUInteger)replaceMatchesInString:(NSMutableString *)s options:(NSMatchingOptions)o range:(NSRange)r withTemplate:(NSString *)t { NSArray *all = [self matchesInString:s options:o range:r]; NSString *old = [[s copy] autorelease]; for (NSTextCheckingResult *m in [all reverseObjectEnumerator]) [s replaceCharactersInRange:[m range] withString:[self replacementStringForResult:m inString:old offset:0 template:t]]; return [all count]; }
- (NSString *)stringByReplacingMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r withTemplate:(NSString *)t { NSMutableString *x = [[s mutableCopy] autorelease]; [self replaceMatchesInString:x options:o range:r withTemplate:t]; return x; }
@end

// What the methods of strings do with NSRegularExpressionSearch. An expression
// with an error is found nowhere.
static NSRegularExpression *of_search(NSString *pattern, NSStringCompareOptions o) {
  return [NSRegularExpression regularExpressionWithPattern:pattern options:o & NSCaseInsensitiveSearch ? NSRegularExpressionCaseInsensitive : 0 error:NULL];
}
static NSMatchingOptions of_match(NSStringCompareOptions o) { return o & NSAnchoredSearch ? NSMatchingAnchored : 0; }

@implementation NSString (MXEExpressions)
- (NSRange)_rangeOfExpression:(NSString *)pattern options:(NSStringCompareOptions)o range:(NSRange)r {
  NSRegularExpression *e = of_search(pattern, o);
  return e ? [e rangeOfFirstMatchInString:self options:of_match(o) range:r] : NSMakeRange(NSNotFound, 0);
}
@end
@implementation NSMutableString (MXEExpressions)
- (NSUInteger)_replaceExpression:(NSString *)pattern with:(NSString *)template options:(NSStringCompareOptions)o range:(NSRange)r {
  return [of_search(pattern, o) replaceMatchesInString:self options:of_match(o) range:r withTemplate:template];
}
@end
