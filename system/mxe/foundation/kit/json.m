// NSJSONSerialization.
#import "../private.h"
#import <Foundation/NSQueries.h>
#include <errno.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { const char *begin, *p, *end; NSUInteger options; int depth; const char *why; } Reader;
static id value(Reader *r);
static void space(Reader *r) { while (r->p < r->end && strchr(" \t\r\n", *r->p) && *r->p) r->p++; }
static id fail(Reader *r, const char *why) { if (!r->why) r->why = why; return nil; }
static int hex(const char *p) { int v = 0; for (int i = 0; i < 4; i++) { char c = p[i]; int d = c >= '0' && c <= '9' ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : -1; if (d < 0) return -1; v = v * 16 + d; } return v; }
static id text(Reader *r) {
  const char *s = ++r->p; while (r->p < r->end && *r->p != '"' && *r->p != '\\' && (unsigned char)*r->p >= 32) r->p++;
  if (r->p < r->end && *r->p == '"') { id o = [[(r->options & NSJSONReadingMutableLeaves ? [NSMutableString alloc] : [NSString alloc]) initWithBytes:s length:(NSUInteger)(r->p - s) encoding:NSUTF8StringEncoding] autorelease]; r->p++; return o ? o : fail(r, "Invalid text"); }
  NSMutableData *d = [NSMutableData dataWithBytes:s length:(NSUInteger)(r->p - s)];
  while (r->p < r->end && *r->p != '"') {
    unsigned char c = (unsigned char)*r->p; if (c < 32) return fail(r, "Unescaped control character");
    if (c != '\\') { const char *b = r->p; while (r->p < r->end && *r->p != '"' && *r->p != '\\' && (unsigned char)*r->p >= 32) r->p++; [d appendBytes:b length:(NSUInteger)(r->p - b)]; continue; }
    if (++r->p >= r->end) break;
    const char *names = "\"\\/bfnrt", *codes = "\"\\/\b\f\n\r\t", *at = strchr(names, *r->p);
    if (*r->p && at) { [d appendBytes:codes + (at - names) length:1]; r->p++; continue; }
    int u = *r->p == 'u' && r->end - r->p > 4 ? hex(r->p + 1) : -1; if (u < 0) return fail(r, "Invalid escape sequence");
    r->p += 5; long full = u;
    if (u >= 0xD800 && u < 0xDC00) { int low = r->end - r->p > 5 && r->p[0] == '\\' && r->p[1] == 'u' ? hex(r->p + 2) : -1; if (low < 0xDC00 || low > 0xDFFF) return fail(r, "Missing low surrogate"); full = 0x10000 + ((u - 0xD800L) << 10) + low - 0xDC00; r->p += 6; }
    else if (u >= 0xDC00 && u < 0xE000) return fail(r, "Missing high surrogate");
    char b[4]; int n = full < 0x80 ? 1 : full < 0x800 ? 2 : full < 0x10000 ? 3 : 4; if (n == 1) b[0] = (char)full; else { for (int i = n - 1; i; i--, full >>= 6) b[i] = (char)(0x80 | (full & 63)); b[0] = (char)((0xF00 >> n) | full); }
    [d appendBytes:b length:(NSUInteger)n];
  }
  if (r->p >= r->end) return fail(r, "Unterminated string");
  r->p++; id o = [[(r->options & NSJSONReadingMutableLeaves ? [NSMutableString alloc] : [NSString alloc]) initWithData:d encoding:NSUTF8StringEncoding] autorelease]; return o ? o : fail(r, "Invalid text");
}
static id number(Reader *r) {
  const char *s = r->p; BOOL whole = YES;
#define DIGITS do { const char *b_ = r->p; while (r->p < r->end && *r->p >= '0' && *r->p <= '9') r->p++; if (r->p == b_) return fail(r, "Number without digits"); } while (0)
  if (*r->p == '-') r->p++;
  const char *first = r->p; DIGITS; if (*first == '0' && r->p - first > 1) return fail(r, "Number with leading zero");
  if (r->p < r->end && *r->p == '.') { whole = NO; r->p++; DIGITS; }
  if (r->p < r->end && (*r->p | 32) == 'e') { whole = NO; r->p++; if (r->p < r->end && (*r->p == '+' || *r->p == '-')) r->p++; DIGITS; }
  size_t n = (size_t)(r->p - s); char small[64], *b = n < sizeof small ? small : malloc(n + 1); memcpy(b, s, n); b[n] = 0; id v = nil;
  if (whole && n < 21) { errno = 0; long long i = strtoll(b, NULL, 10); if (!errno) v = [NSNumber numberWithLongLong:i]; else if (*b != '-') { errno = 0; unsigned long long u = strtoull(b, NULL, 10); if (!errno) v = [NSNumber numberWithUnsignedLongLong:u]; } }
  if (!v) { double d = strtod(b, NULL); v = isfinite(d) ? [NSNumber numberWithDouble:d] : fail(r, "Number is too large"); }
  if (b != small) free(b);
  return v;
}
static id word(Reader *r, const char *w, id v) { size_t n = strlen(w); if ((size_t)(r->end - r->p) < n || memcmp(r->p, w, n)) return fail(r, "Invalid value"); r->p += n; return v; }
static id container(Reader *r, BOOL object) {
  if (++r->depth > 512) return fail(r, "Too many nested arrays or dictionaries");
  id all = object ? (id)[NSMutableDictionary dictionary] : [NSMutableArray array]; char close = object ? '}' : ']'; r->p++; space(r);
  if (r->p < r->end && *r->p == close) r->p++;
  else for (;;) {
    id k = nil; space(r);
    if (object) { if (r->p >= r->end || *r->p != '"') return fail(r, "No string key for value in object"); if (!(k = text(r))) return nil; space(r); if (r->p >= r->end || *r->p != ':') return fail(r, "No value for key in object"); r->p++; }
    id v = value(r); if (!v) return nil;
    if (object) [all setObject:v forKey:k]; else [all addObject:v];
    space(r); if (r->p >= r->end) return fail(r, "Unexpected end of file");
    if (*r->p == close) { r->p++; break; }
    if (*r->p++ != ',') { r->p--; return fail(r, "Badly formed object or array"); }
  }
  r->depth--; return r->options & NSJSONReadingMutableContainers ? all : [[all copy] autorelease];
}
static id value(Reader *r) {
  space(r); if (r->p >= r->end) return fail(r, "Unexpected end of file");
  switch (*r->p) {
    case '{': return container(r, YES); case '[': return container(r, NO); case '"': return text(r);
    case 't': return word(r, "true", [NSNumber numberWithBool:YES]); case 'f': return word(r, "false", [NSNumber numberWithBool:NO]); case 'n': return word(r, "null", [NSNull null]);
    default: return *r->p == '-' || (*r->p >= '0' && *r->p <= '9') ? number(r) : fail(r, "Invalid value");
  }
}

static void quote(NSMutableData *d, NSString *s, NSUInteger o) {
  NSData *u = [s dataUsingEncoding:NSUTF8StringEncoding]; const char *p = [u bytes], *end = p + [u length]; [d appendBytes:"\"" length:1];
  while (p < end) {
    const char *b = p; while (p < end && (unsigned char)*p >= 32 && *p != '"' && *p != '\\' && (*p != '/' || o & NSJSONWritingWithoutEscapingSlashes)) p++;
    if (p > b) [d appendBytes:b length:(NSUInteger)(p - b)];
    if (p >= end) break;
    char x[8]; const char *names = "\b\f\n\r\t", *at = *p ? strchr(names, *p) : NULL; int n = at ? snprintf(x, sizeof x, "\\%c", "bfnrt"[at - names]) : (unsigned char)*p < 32 ? snprintf(x, sizeof x, "\\u%04x", *p) : snprintf(x, sizeof x, "\\%c", *p); [d appendBytes:x length:(NSUInteger)n]; p++;
  }
  [d appendBytes:"\"" length:1];
}
static BOOL valid(id o, int depth) {
  if (depth > 512) return NO;
  if ([o isKindOfClass:[NSString class]] || o == [NSNull null]) return YES;
  if ([o isKindOfClass:[NSNumber class]]) return isfinite([o doubleValue]);
  if ([o isKindOfClass:[NSArray class]]) { for (id x in o) if (!valid(x, depth + 1)) return NO; return YES; }
  if ([o isKindOfClass:[NSDictionary class]]) { for (id k in o) if (![k isKindOfClass:[NSString class]] || !valid([o objectForKey:k], depth + 1)) return NO; return YES; }
  return NO;
}
static void add(NSMutableData *d, const char *s) { [d appendBytes:s length:strlen(s)]; }
static void line(NSMutableData *d, NSUInteger o, int depth) { if (!(o & NSJSONWritingPrettyPrinted)) return; add(d, "\n"); for (int i = 0; i < depth; i++) add(d, "  "); }
static void write_value(NSMutableData *d, id o, NSUInteger w, int depth) {
  BOOL pretty = (w & NSJSONWritingPrettyPrinted) != 0, first = YES;
  if ([o isKindOfClass:[NSString class]]) quote(d, o, w);
  else if (o == [NSNull null]) add(d, "null");
  else if ([o isKindOfClass:[NSNumber class]]) {
    char b[40];
    if (CFGetTypeID((CFTypeRef)o) == CFBooleanGetTypeID()) add(d, [o boolValue] ? "true" : "false");
    else if (!CFNumberIsFloatType((CFNumberRef)o)) { if (*[o objCType] == 'Q') snprintf(b, sizeof b, "%llu", [o unsignedLongLongValue]); else snprintf(b, sizeof b, "%lld", [o longLongValue]); add(d, b); }
    // The shortest text that gives the same number.
    else { double x = [o doubleValue]; for (int n = 15; n < 18; n++) { snprintf(b, sizeof b, "%.*g", n, x); if (strtod(b, NULL) == x) break; } add(d, b); }
  } else if ([o isKindOfClass:[NSArray class]]) {
    add(d, "["); for (id x in o) { if (!first) add(d, ","); first = NO; line(d, w, depth + 1); write_value(d, x, w, depth + 1); } if (!first || pretty) line(d, w, depth); add(d, "]");
  } else {
    NSArray *k = [o allKeys]; if (w & NSJSONWritingSortedKeys) k = [k sortedArrayUsingComparator:^NSComparisonResult(id a, id b) { return [a compare:b options:NSNumericSearch | NSCaseInsensitiveSearch | NSForcedOrderingSearch]; }];
    add(d, "{"); for (id x in k) { if (!first) add(d, ","); first = NO; line(d, w, depth + 1); quote(d, x, w); add(d, pretty ? " : " : ":"); write_value(d, [o objectForKey:x], w, depth + 1); } if (!first || pretty) line(d, w, depth); add(d, "}");
  }
}
static BOOL is_container(id o) { return [o isKindOfClass:[NSArray class]] || [o isKindOfClass:[NSDictionary class]]; }
@implementation NSJSONSerialization
+ (BOOL)isValidJSONObject:(id)o { return is_container(o) && valid(o, 0); }
+ (NSData *)dataWithJSONObject:(id)o options:(NSJSONWritingOptions)w error:(NSError **)e {
  if (!is_container(o) && !(w & NSJSONWritingFragmentsAllowed)) _MXERaise(NSInvalidArgumentException, @"*** +[NSJSONSerialization dataWithJSONObject:options:error:]: Invalid top-level type in JSON write");
  if (!valid(o, 0)) _MXERaise(NSInvalidArgumentException, @"Invalid type in JSON write (%@)", [o class]);
  NSMutableData *d = [NSMutableData data]; write_value(d, o, w, 0); return d;
}
+ (id)JSONObjectWithData:(NSData *)d options:(NSJSONReadingOptions)o error:(NSError **)e {
  if (!d) _MXERaise(NSInvalidArgumentException, @"data parameter is nil");
  const unsigned char *b = [d bytes]; NSUInteger n = [d length], skip = n >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF ? 3 : 0;
  // Other encodings have zeros or a mark in the first four bytes.
  if (n >= 2 && !skip && (!b[0] || !b[1] || (b[0] == 0xFF && b[1] == 0xFE) || (b[0] == 0xFE && b[1] == 0xFF))) {
    NSStringEncoding c = n >= 4 && !b[0] && !b[1] ? NSUTF32BigEndianStringEncoding : n >= 4 && !b[2] && !b[3] ? NSUTF32LittleEndianStringEncoding : !b[0] || b[0] == 0xFE ? NSUTF16BigEndianStringEncoding : NSUTF16LittleEndianStringEncoding; NSUInteger mark = b[0] >= 0xFE ? c == NSUTF32LittleEndianStringEncoding ? 4 : 2 : 0;
    NSString *s = [[[NSString alloc] initWithData:[d subdataWithRange:NSMakeRange(mark, n - mark)] encoding:c] autorelease]; d = [s dataUsingEncoding:NSUTF8StringEncoding]; b = [d bytes]; n = [d length];
  }
  Reader r = {(const char *)b, (const char *)b + skip, (const char *)b + n, o, 0, NULL}; id v = value(&r);
  if (v) { space(&r); if (r.p < r.end) v = fail(&r, "Garbage at end"); else if (!is_container(v) && !(o & NSJSONReadingFragmentsAllowed)) { r.p = r.begin; v = fail(&r, "JSON text did not start with array or object and option to allow fragments not set."); } }
  if (!v && e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:3840 userInfo:[NSDictionary dictionaryWithObjectsAndKeys:[NSString stringWithFormat:@"%s around character %ld.", r.why, (long)(r.p - r.begin)], NSDebugDescriptionErrorKey, [NSNumber numberWithLong:r.p - r.begin], @"NSJSONSerializationErrorIndex", nil]];
  return v;
}
@end
