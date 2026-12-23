// Reads numbers and words one after the other from a text.
#import <Foundation/Foundation.h>
#include <limits.h>
#include <stdlib.h>

@implementation NSScanner { NSString *_text; NSUInteger _at; NSCharacterSet *_skip; BOOL _exact; id _locale; }
+ (id)scannerWithString:(NSString *)s { return [[[self alloc] initWithString:s] autorelease]; } + (id)localizedScannerWithString:(NSString *)s { NSScanner *n = [self scannerWithString:s]; [n setLocale:[NSLocale currentLocale]]; return n; }
- (id)initWithString:(NSString *)s { if ((self = [super init])) { _text = [s copy]; _skip = [[NSCharacterSet whitespaceAndNewlineCharacterSet] copy]; } return self; } - (void)dealloc { [_text release]; [_skip release]; [_locale release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSScanner *n = [[[self class] alloc] initWithString:_text]; n->_at = _at; n->_exact = _exact; [n setCharactersToBeSkipped:_skip]; [n setLocale:_locale]; return n; }
- (NSString *)string { return _text; } - (NSUInteger)scanLocation { return _at; } - (void)setScanLocation:(NSUInteger)i { if (i > [_text length]) [NSException raise:NSRangeException format:@"scan location %lu is out of bounds", (unsigned long)i]; _at = i; }
- (NSCharacterSet *)charactersToBeSkipped { return _skip; } - (void)setCharactersToBeSkipped:(NSCharacterSet *)c { [_skip autorelease]; _skip = [c copy]; } - (BOOL)caseSensitive { return _exact; } - (void)setCaseSensitive:(BOOL)y { _exact = y; } - (id)locale { return _locale; } - (void)setLocale:(id)l { [_locale autorelease]; _locale = [l retain]; }
- (NSUInteger)_begin { NSUInteger i = _at, n = [_text length]; if (_skip) while (i < n && [_skip characterIsMember:[_text characterAtIndex:i]]) i++; return i; } - (BOOL)isAtEnd { return [self _begin] >= [_text length]; }
- (BOOL)_take:(NSRange)r into:(NSString **)v { if (!r.length) return NO; if (v) *v = [_text substringWithRange:r]; _at = NSMaxRange(r); return YES; }
static BOOL digit(unichar c) { return c >= '0' && c <= '9'; }
- (unichar)_character:(NSUInteger)i { return i < [_text length] ? [_text characterAtIndex:i] : 0; }
// The sign, the value without it, and whether it was too large for 64 bits.
- (BOOL)_whole:(unsigned long long *)v negative:(BOOL *)minus over:(BOOL *)over {
  NSUInteger i = [self _begin]; unichar c = [self _character:i]; *minus = c == '-'; if (c == '-' || c == '+') i++; if (!digit([self _character:i])) return NO; *v = 0; *over = NO; for (; digit(c = [self _character:i]); i++) if (__builtin_mul_overflow(*v, 10ull, v) || __builtin_add_overflow(*v, (unsigned long long)(c - '0'), v)) *over = YES; _at = i; return YES;
}
- (BOOL)scanLongLong:(long long *)v { unsigned long long n; BOOL minus, over; if (![self _whole:&n negative:&minus over:&over]) return NO; if (v) *v = over || n > (unsigned long long)LLONG_MAX ? (minus ? LLONG_MIN : LLONG_MAX) : minus ? -(long long)n : (long long)n; return YES; }
- (BOOL)scanUnsignedLongLong:(unsigned long long *)v { unsigned long long n; BOOL minus, over; if (![self _whole:&n negative:&minus over:&over]) return NO; if (v) *v = over ? ULLONG_MAX : minus ? 0 - n : n; return YES; }
- (BOOL)scanInteger:(NSInteger *)v { long long n; if (![self scanLongLong:&n]) return NO; if (v) *v = (NSInteger)n; return YES; } - (BOOL)scanInt:(int *)v { long long n; if (![self scanLongLong:&n]) return NO; if (v) *v = n > INT_MAX ? INT_MAX : n < INT_MIN ? INT_MIN : (int)n; return YES; }
- (BOOL)scanDouble:(double *)v {
  NSUInteger from = [self _begin], i = from; unichar point = '.', c = [self _character:i]; NSString *p = _locale ? [_locale objectForKey:NSLocaleDecimalSeparator] : nil; if ([p length] == 1) point = [p characterAtIndex:0]; if (c == '-' || c == '+') i++; NSUInteger digits = 0; while (digit([self _character:i])) { i++; digits++; }
  NSUInteger dot = NSNotFound; if ([self _character:i] == point) { NSUInteger k = i + 1, more = 0; while (digit([self _character:k])) { k++; more++; } if (digits + more) { dot = i - from; i = k; digits += more; } } if (!digits) return NO; c = [self _character:i]; if (c == 'e' || c == 'E') { NSUInteger k = i + 1; c = [self _character:k]; if (c == '-' || c == '+') k++; if (digit([self _character:k])) { while (digit([self _character:k])) k++; i = k; } }
  NSString *s = [_text substringWithRange:NSMakeRange(from, i - from)]; if (dot != NSNotFound) s = [s stringByReplacingCharactersInRange:NSMakeRange(dot, 1) withString:@"."]; _at = i; if (v) *v = strtod([s UTF8String], NULL); return YES;
}
- (BOOL)scanFloat:(float *)v { double d; if (![self scanDouble:&d]) return NO; if (v) *v = (float)d; return YES; }
- (BOOL)scanHexLongLong:(unsigned long long *)v {
  NSUInteger i = [self _begin]; if ([self _character:i] == '0' && ([self _character:i + 1] | 32) == 'x') i += 2; unsigned long long n = 0; NSUInteger from = i; BOOL over = NO; for (;; i++) { unichar c = [self _character:i], l = c | 32; int d = digit(c) ? c - '0' : l >= 'a' && l <= 'f' ? l - 'a' + 10 : -1; if (d < 0) break; over |= n >> 60 != 0; n = n << 4 | (unsigned)d; } if (i == from) return NO; _at = i; if (v) *v = over ? ULLONG_MAX : n; return YES;
}
- (BOOL)scanHexInt:(unsigned *)v { unsigned long long n; if (![self scanHexLongLong:&n]) return NO; if (v) *v = n > UINT_MAX ? UINT_MAX : (unsigned)n; return YES; }
- (NSStringCompareOptions)_how { return _exact ? 0 : NSCaseInsensitiveSearch; }
- (BOOL)scanString:(NSString *)s intoString:(NSString **)v { NSUInteger i = [self _begin]; if (![s length]) return NO; return [self _take:[_text rangeOfString:s options:[self _how] | NSAnchoredSearch range:NSMakeRange(i, [_text length] - i)] into:v]; }
- (BOOL)scanUpToString:(NSString *)s intoString:(NSString **)v { NSUInteger i = [self _begin], n = [_text length]; NSRange r = [s length] ? [_text rangeOfString:s options:[self _how] range:NSMakeRange(i, n - i)] : NSMakeRange(NSNotFound, 0); return [self _take:NSMakeRange(i, (r.location == NSNotFound ? n : r.location) - i) into:v]; }
- (BOOL)scanCharactersFromSet:(NSCharacterSet *)c intoString:(NSString **)v { NSUInteger i = [self _begin], k = i, n = [_text length]; while (k < n && [c characterIsMember:[_text characterAtIndex:k]]) k++; return [self _take:NSMakeRange(i, k - i) into:v]; }
- (BOOL)scanUpToCharactersFromSet:(NSCharacterSet *)c intoString:(NSString **)v { NSUInteger i = [self _begin], k = i, n = [_text length]; while (k < n && ![c characterIsMember:[_text characterAtIndex:k]]) k++; return [self _take:NSMakeRange(i, k - i) into:v]; }
@end
