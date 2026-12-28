// NSPredicate, NSExpression and the language that describes them.
#import "../private.h"
#include "../coding.h"
#import <Foundation/NSQueries.h>
#include <ctype.h>
#include <math.h>

@interface NSExpression (MXEExpression)
- (NSExpression *)_with:(NSDictionary *)v;
@end
@interface NSPredicate (MXEPredicate)
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c;
@end

// ---- NSExpression

static NSNumber *of(double d) { return d == floor(d) && fabs(d) < 9e15 ? [NSNumber numberWithLongLong:(long long)d] : [NSNumber numberWithDouble:d]; }
static NSArray *list(id v) { return !v ? [NSArray array] : [v isKindOfClass:[NSArray class]] ? v : [v isKindOfClass:[NSDictionary class]] ? [v allValues] : [v respondsToSelector:@selector(allObjects)] ? [v allObjects] : [NSArray arrayWithObject:v]; }
static id call(NSString *f, NSArray *a) {
  id x = [a count] ? [a objectAtIndex:0] : nil, y = [a count] > 1 ? [a objectAtIndex:1] : nil; if (x == [NSNull null]) x = nil; if (y == [NSNull null]) y = nil;
#define IS(name) [f isEqualToString:@name]
  if (IS("add:to:")) return x && y ? of([x doubleValue] + [y doubleValue]) : nil;
  if (IS("from:subtract:")) return x && y ? of([x doubleValue] - [y doubleValue]) : nil;
  if (IS("multiply:by:")) return x && y ? of([x doubleValue] * [y doubleValue]) : nil;
  // Two whole numbers give a whole number.
  if (IS("divide:by:")) { if (!x || !y) return nil; BOOL whole = [x isKindOfClass:[NSNumber class]] && [y isKindOfClass:[NSNumber class]] && !CFNumberIsFloatType((CFNumberRef)x) && !CFNumberIsFloatType((CFNumberRef)y); if (whole && ![y longLongValue]) _MXERaise(NSInvalidArgumentException, @"Division by zero"); return whole ? of(trunc([x doubleValue] / [y doubleValue])) : [NSNumber numberWithDouble:[x doubleValue] / [y doubleValue]]; }
  if (IS("raise:toPower:")) return x && y ? of(pow([x doubleValue], [y doubleValue])) : nil;
  if (IS("modulus:by:")) { if (!x || !y) return nil; if (![y longLongValue]) _MXERaise(NSInvalidArgumentException, @"Division by zero"); return [NSNumber numberWithLongLong:[y longLongValue] == -1 ? 0 : [x longLongValue] % [y longLongValue]]; }
  if (IS("sqrt:")) return of(sqrt([x doubleValue]));
  if (IS("abs:")) return of(fabs([x doubleValue]));
  if (IS("ceiling:")) return of(ceil([x doubleValue]));
  if (IS("floor:")) return of(floor([x doubleValue]));
  if (IS("trunc:")) return of(trunc([x doubleValue]));
  if (IS("ln:")) return of(log([x doubleValue]));
  if (IS("log:")) return of(log10([x doubleValue]));
  if (IS("exp:")) return of(exp([x doubleValue]));
  if (IS("uppercase:")) return [x uppercaseString];
  if (IS("lowercase:")) return [x lowercaseString];
  if (IS("length:")) return [NSNumber numberWithUnsignedInteger:[x length]];
  if (IS("now")) return [NSDate date];
  if (IS("random")) return [NSNumber numberWithDouble:arc4random() / 4294967296.0];
  if (IS("count:")) return [NSNumber numberWithUnsignedInteger:[list(x) count]];
  if (IS("sum:") || IS("average:") || IS("min:") || IS("max:")) { NSArray *all = [a count] > 1 ? a : list(x); return [all valueForKeyPath:IS("sum:") ? @"@sum.self" : IS("average:") ? @"@avg.self" : IS("min:") ? @"@min.self" : @"@max.self"]; }
  if (IS("objectFrom:withIndex:")) {
    if ([x isKindOfClass:[NSDictionary class]]) return [x objectForKey:y];
    if ([y isEqual:@"FIRST"]) return [x firstObject];
    if ([y isEqual:@"LAST"]) return [x lastObject];
    if ([y isEqual:@"SIZE"]) return [NSNumber numberWithUnsignedInteger:[x count]];
    return [x objectAtIndex:[y unsignedIntegerValue]];
  }
  if (IS("castObject:toType:")) return [y isEqual:@"NSString"] ? [x description] : [y isEqual:@"NSNumber"] ? of([x doubleValue]) : [y isEqual:@"NSDate"] ? ([x isKindOfClass:[NSDate class]] ? x : [NSDate dateWithTimeIntervalSinceReferenceDate:[x doubleValue]]) : x;
  _MXERaise(NSInvalidArgumentException, @"Unsupported function expression %@", f);
}
static NSString *quoted(NSString *s) { return [NSString stringWithFormat:@"\"%@\"", [[s stringByReplacingOccurrencesOfString:@"\\" withString:@"\\\\"] stringByReplacingOccurrencesOfString:@"\"" withString:@"\\\""]]; }

@implementation NSExpression
static NSExpression *make(NSExpressionType t, id v, NSExpression *operand, NSArray *a) { NSExpression *e = [[[NSExpression alloc] init] autorelease]; e->_type = t; e->_value = [v retain]; e->_operand = [operand retain]; e->_arguments = [a copy]; return e; }
+ (NSExpression *)expressionForConstantValue:(id)v { return make(NSConstantValueExpressionType, v, nil, nil); }
+ (NSExpression *)expressionForEvaluatedObject { return make(NSEvaluatedObjectExpressionType, nil, nil, nil); }
+ (NSExpression *)expressionForVariable:(NSString *)n { return make(NSVariableExpressionType, n, nil, nil); }
+ (NSExpression *)expressionForKeyPath:(NSString *)p { return make(NSKeyPathExpressionType, p, nil, nil); }
+ (NSExpression *)expressionForFunction:(NSString *)n arguments:(NSArray *)a { return make(NSFunctionExpressionType, n, nil, a); }
+ (NSExpression *)expressionForAggregate:(NSArray *)a { return make(NSAggregateExpressionType, nil, nil, a); }
- (void)dealloc { [_value release]; [_operand release]; [_arguments release]; [super dealloc]; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]]; NOTHING; }
- (void)encodeWithCoder:(NSCoder *)c { _MXERaise(NSInvalidArgumentException, @"%@ cannot be archived yet", [self class]); }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSExpressionType)expressionType { return _type; }
- (id)constantValue { return _type == NSConstantValueExpressionType ? _value : nil; }
- (NSString *)keyPath { return _type == NSKeyPathExpressionType ? _value : nil; }
- (NSString *)function { return _type == NSFunctionExpressionType ? _value : nil; }
- (NSString *)variable { return _type == NSVariableExpressionType ? _value : nil; }
- (NSExpression *)operand { return _operand; }
- (NSArray *)arguments { return _arguments; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSExpression class]] && [[o description] isEqual:[self description]]); }
- (NSUInteger)hash { return [[self description] hash]; }
- (id)expressionValueWithObject:(id)o context:(NSMutableDictionary *)c {
  switch (_type) {
    case NSConstantValueExpressionType: return _value == [NSNull null] ? nil : _value;
    case NSEvaluatedObjectExpressionType: return o;
    case NSVariableExpressionType: { id v = [c objectForKey:_value]; if (!v) _MXERaise(NSInvalidArgumentException, @"Can't get value for '%@' in bindings %@.", _value, c); return v == [NSNull null] ? nil : v; }
    case NSKeyPathExpressionType: { id v = [_operand ? [_operand expressionValueWithObject:o context:c] : o valueForKeyPath:_value]; return v == [NSNull null] ? nil : v; }
    case NSAggregateExpressionType: case NSFunctionExpressionType: {
      NSMutableArray *a = [NSMutableArray array]; for (NSExpression *e in _arguments) { id v = [e expressionValueWithObject:o context:c]; [a addObject:v ? v : [NSNull null]]; }
      return _type == NSAggregateExpressionType ? a : call(_value, a);
    }
    case NSSubqueryExpressionType: {
      NSMutableArray *a = [NSMutableArray array]; NSMutableDictionary *inner = c ? [[c mutableCopy] autorelease] : [NSMutableDictionary dictionary]; NSString *name = [[_arguments objectAtIndex:0] variable]; NSPredicate *p = [_arguments objectAtIndex:1];
      for (id x in [_operand expressionValueWithObject:o context:c]) { [inner setObject:x forKey:name]; if ([p _evaluate:x with:inner]) [a addObject:x]; }
      return a;
    }
    default: _MXERaise(NSInvalidArgumentException, @"Unsupported expression");
  }
}
- (NSString *)description {
  switch (_type) {
    case NSConstantValueExpressionType: return !_value || _value == [NSNull null] ? @"nil" : [_value isKindOfClass:[NSString class]] ? quoted(_value) : [_value isKindOfClass:[NSArray class]] ? [make(NSAggregateExpressionType, nil, nil, [_value valueForKey:@"_mxeConstant"]) description] : [_value isKindOfClass:[NSDate class]] ? [NSString stringWithFormat:@"CAST(%f, \"NSDate\")", [_value timeIntervalSinceReferenceDate]] : [_value description];
    case NSEvaluatedObjectExpressionType: return @"SELF";
    case NSVariableExpressionType: return [@"$" stringByAppendingString:_value];
    case NSKeyPathExpressionType: return _operand ? [NSString stringWithFormat:@"%@.%@", _operand, _value] : _value;
    case NSAggregateExpressionType: return [NSString stringWithFormat:@"{%@}", [[_arguments valueForKey:@"description"] componentsJoinedByString:@", "]];
    case NSSubqueryExpressionType: return [NSString stringWithFormat:@"SUBQUERY(%@, %@, %@)", _operand, [_arguments objectAtIndex:0], [_arguments objectAtIndex:1]];
    default: {
      NSArray *a = [_arguments valueForKey:@"description"]; NSDictionary *signs = [NSDictionary dictionaryWithObjectsAndKeys:@"+", @"add:to:", @"-", @"from:subtract:", @"*", @"multiply:by:", @"/", @"divide:by:", @"**", @"raise:toPower:", nil]; NSString *s = [signs objectForKey:_value];
      if (s) return [NSString stringWithFormat:@"%@ %@ %@", [a objectAtIndex:0], s, [a objectAtIndex:1]];
      if ([_value isEqualToString:@"objectFrom:withIndex:"]) return [NSString stringWithFormat:@"%@[%@]", [a objectAtIndex:0], [a objectAtIndex:1]];
      if ([_value isEqualToString:@"castObject:toType:"]) return [NSString stringWithFormat:@"CAST(%@, %@)", [a objectAtIndex:0], [a objectAtIndex:1]];
      return [NSString stringWithFormat:@"%@(%@)", [_value stringByReplacingOccurrencesOfString:@":" withString:@""], [a componentsJoinedByString:@", "]];
    }
  }
}
- (NSExpression *)_with:(NSDictionary *)v {
  if (_type == NSVariableExpressionType) { id x = [v objectForKey:_value]; return x ? [NSExpression expressionForConstantValue:x] : self; }
  NSMutableArray *a = nil; if (_arguments) { a = [NSMutableArray array]; for (id e in _arguments) [a addObject:[e isKindOfClass:[NSPredicate class]] ? [e predicateWithSubstitutionVariables:v] : _type == NSSubqueryExpressionType ? e : [e _with:v]]; }
  return make(_type, _value, [_operand _with:v], a);
}
@end
@implementation NSObject (MXEConstant)
- (NSExpression *)_mxeConstant { return [NSExpression expressionForConstantValue:self]; }
@end

// ---- Predicates

PRIVATE @interface MXEConstantPredicate : NSPredicate { @public BOOL _value; }
@end
PRIVATE @interface MXEBlockPredicate : NSPredicate { @public BOOL (^_block)(id, NSDictionary *); }
@end
@implementation NSPredicate
static NSPredicate *parse(NSString *f, va_list *v, NSArray *a);
+ (NSPredicate *)predicateWithFormat:(NSString *)f, ... { va_list v; va_start(v, f); NSPredicate *p = [self predicateWithFormat:f arguments:v]; va_end(v); return p; }
+ (NSPredicate *)predicateWithFormat:(NSString *)f arguments:(va_list)v { va_list c; va_copy(c, v); @try { return parse(f, &c, nil); } @finally { va_end(c); } }
+ (NSPredicate *)predicateWithFormat:(NSString *)f argumentArray:(NSArray *)a { return parse(f, NULL, a ? a : [NSArray array]); }
+ (NSPredicate *)predicateWithValue:(BOOL)v { MXEConstantPredicate *p = [[[MXEConstantPredicate alloc] init] autorelease]; p->_value = v; return p; }
+ (NSPredicate *)predicateWithBlock:(BOOL (^)(id, NSDictionary *))b { MXEBlockPredicate *p = [[[MXEBlockPredicate alloc] init] autorelease]; p->_block = [b copy]; return p; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]]; NOTHING; }
- (void)encodeWithCoder:(NSCoder *)c { _MXERaise(NSInvalidArgumentException, @"%@ cannot be archived yet", [self class]); }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSString *)predicateFormat { return @""; }
- (NSString *)description { return [self predicateFormat]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSPredicate class]] && [[o predicateFormat] isEqual:[self predicateFormat]]); }
- (NSUInteger)hash { return [[self predicateFormat] hash]; }
- (id)predicateWithSubstitutionVariables:(NSDictionary *)v { return self; }
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c { return [self evaluateWithObject:o substitutionVariables:c]; }
- (BOOL)evaluateWithObject:(id)o { return [self evaluateWithObject:o substitutionVariables:nil]; }
- (BOOL)evaluateWithObject:(id)o substitutionVariables:(NSDictionary *)v { if ([self methodForSelector:@selector(_evaluate:with:)] == [NSPredicate instanceMethodForSelector:@selector(_evaluate:with:)]) _MXEAbstract(self, _cmd); return [self _evaluate:o with:[[v mutableCopy] autorelease]]; }
@end
@implementation MXEConstantPredicate
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c { return _value; }
- (NSString *)predicateFormat { return _value ? @"TRUEPREDICATE" : @"FALSEPREDICATE"; }
@end
@implementation MXEBlockPredicate
- (void)dealloc { [_block release]; [super dealloc]; }
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c { return _block(o, c); }
- (BOOL)isEqual:(id)o { return o == self; }
- (NSString *)predicateFormat { return [NSString stringWithFormat:@"BLOCKPREDICATE(%p)", _block]; }
@end
@implementation NSCompoundPredicate
- (id)initWithType:(NSCompoundPredicateType)t subpredicates:(NSArray *)p { if ((self = [super init])) { _type = t; _parts = [p copy]; } return self; }
- (void)dealloc { [_parts release]; [super dealloc]; }
+ (NSCompoundPredicate *)andPredicateWithSubpredicates:(NSArray *)p { return [[[self alloc] initWithType:NSAndPredicateType subpredicates:p] autorelease]; }
+ (NSCompoundPredicate *)orPredicateWithSubpredicates:(NSArray *)p { return [[[self alloc] initWithType:NSOrPredicateType subpredicates:p] autorelease]; }
+ (NSCompoundPredicate *)notPredicateWithSubpredicate:(NSPredicate *)p { return [[[self alloc] initWithType:NSNotPredicateType subpredicates:[NSArray arrayWithObject:p]] autorelease]; }
- (NSCompoundPredicateType)compoundPredicateType { return _type; }
- (NSArray *)subpredicates { return _parts; }
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c {
  if (_type == NSNotPredicateType) return ![[_parts firstObject] _evaluate:o with:c];
  BOOL any = _type == NSOrPredicateType; for (NSPredicate *p in _parts) if ([p _evaluate:o with:c] == any) return any;
  return !any;
}
- (id)predicateWithSubstitutionVariables:(NSDictionary *)v { NSMutableArray *a = [NSMutableArray array]; for (NSPredicate *p in _parts) [a addObject:[p predicateWithSubstitutionVariables:v]]; return [[[NSCompoundPredicate alloc] initWithType:_type subpredicates:a] autorelease]; }
- (NSString *)predicateFormat {
  NSMutableArray *a = [NSMutableArray array]; for (NSPredicate *p in _parts) [a addObject:[p isKindOfClass:[NSCompoundPredicate class]] && [(NSCompoundPredicate *)p compoundPredicateType] != NSNotPredicateType ? [NSString stringWithFormat:@"(%@)", [p predicateFormat]] : [p predicateFormat]];
  if (_type == NSNotPredicateType) return [@"NOT " stringByAppendingString:[a firstObject]];
  return ![a count] ? _type == NSAndPredicateType ? @"TRUEPREDICATE" : @"FALSEPREDICATE" : [a componentsJoinedByString:_type == NSAndPredicateType ? @" AND " : @" OR "];
}
@end

static NSString *fold(id v, NSUInteger o) { NSString *s = [v isKindOfClass:[NSString class]] ? v : [v description]; NSUInteger f = (o & 1 ? NSCaseInsensitiveSearch : 0) | (o & 2 ? NSDiacriticInsensitiveSearch : 0); return f ? [s stringByFoldingWithOptions:f locale:nil] : s; }
// `*` stands for any text and `?` for one character.
static BOOL like(NSString *s, NSString *p) {
  NSUInteger i = 0, j = 0, n = [s length], m = [p length], star = NSNotFound, back = 0;
  while (i < n) {
    unichar c = j < m ? [p characterAtIndex:j] : 0; NSUInteger skip = 1; BOOL plain = NO; if (c == '\\' && j + 1 < m) { c = [p characterAtIndex:j + 1]; skip = 2; plain = YES; }
    if (j < m && c == '*' && !plain) { star = j++; back = i; } else if (j < m && ((c == '?' && !plain) || c == [s characterAtIndex:i])) { i++; j += skip; } else if (star != NSNotFound) { j = star + 1; i = ++back; } else return NO;
  }
  while (j < m && [p characterAtIndex:j] == '*') j++;
  return j == m;
}
static BOOL compare(id a, id b, NSPredicateOperatorType t, NSUInteger o) {
  if (a == [NSNull null]) a = nil;
  if (b == [NSNull null]) b = nil;
  BOOL texts = [a isKindOfClass:[NSString class]] && [b isKindOfClass:[NSString class]];
  switch (t) {
    case NSEqualToPredicateOperatorType: case NSNotEqualToPredicateOperatorType: { BOOL same = a == b || (texts && o ? [fold(a, o) isEqualToString:fold(b, o)] : [a isEqual:b]); return same == (t == NSEqualToPredicateOperatorType); }
    case NSInPredicateOperatorType: case NSContainsPredicateOperatorType: {
      id whole = t == NSInPredicateOperatorType ? b : a, part = t == NSInPredicateOperatorType ? a : b; if (!whole) return NO;
      if ([whole isKindOfClass:[NSString class]]) return part && [fold(whole, o) rangeOfString:fold(part, o)].length;
      for (id x in list(whole)) if (compare(x, part, NSEqualToPredicateOperatorType, o)) return YES;
      return NO;
    }
    case NSBetweenPredicateOperatorType: { NSArray *r = list(b); if ([r count] != 2) _MXERaise(NSInvalidArgumentException, @"BETWEEN needs two values"); return compare(a, [r objectAtIndex:0], NSGreaterThanOrEqualToPredicateOperatorType, o) && compare(a, [r objectAtIndex:1], NSLessThanOrEqualToPredicateOperatorType, o); }
    default: break;
  }
  if (!a || !b) return NO;
  switch (t) {
    case NSBeginsWithPredicateOperatorType: return [fold(a, o) hasPrefix:fold(b, o)];
    case NSEndsWithPredicateOperatorType: return [fold(a, o) hasSuffix:fold(b, o)];
    case NSLikePredicateOperatorType: return like(fold(a, o), fold(b, o));
    case NSMatchesPredicateOperatorType: {
      NSError *e = nil; NSString *s = fold(a, o & 2); NSRegularExpression *x = [NSRegularExpression regularExpressionWithPattern:[NSString stringWithFormat:@"(?:%@)\\z", fold(b, o & 2)] options:o & 1 ? NSRegularExpressionCaseInsensitive : 0 error:&e];
      if (!x) _MXERaise(NSInvalidArgumentException, @"Can't do regex matching, reason: Can't open pattern (string %@, pattern %@)", a, b);
      return [x firstMatchInString:s options:NSMatchingAnchored range:NSMakeRange(0, [s length])] != nil;
    }
    default: {
      NSComparisonResult r = texts && o ? [fold(a, o) compare:fold(b, o)] : [a compare:b];
      return t == NSLessThanPredicateOperatorType ? r < 0 : t == NSLessThanOrEqualToPredicateOperatorType ? r <= 0 : t == NSGreaterThanPredicateOperatorType ? r > 0 : r >= 0;
    }
  }
}
@implementation NSComparisonPredicate
+ (NSComparisonPredicate *)predicateWithLeftExpression:(NSExpression *)l rightExpression:(NSExpression *)r modifier:(NSComparisonPredicateModifier)m type:(NSPredicateOperatorType)t options:(NSComparisonPredicateOptions)o { return [[[self alloc] initWithLeftExpression:l rightExpression:r modifier:m type:t options:o] autorelease]; }
- (id)initWithLeftExpression:(NSExpression *)l rightExpression:(NSExpression *)r modifier:(NSComparisonPredicateModifier)m type:(NSPredicateOperatorType)t options:(NSComparisonPredicateOptions)o { if ((self = [super init])) { _left = [l retain]; _right = [r retain]; _modifier = m; _type = t; _options = o; } return self; }
- (void)dealloc { [_left release]; [_right release]; [super dealloc]; }
- (NSPredicateOperatorType)predicateOperatorType { return _type; }
- (NSComparisonPredicateModifier)comparisonPredicateModifier { return _modifier; }
- (NSExpression *)leftExpression { return _left; }
- (NSExpression *)rightExpression { return _right; }
- (NSComparisonPredicateOptions)options { return _options; }
- (BOOL)_evaluate:(id)o with:(NSMutableDictionary *)c {
  id a = [_left expressionValueWithObject:o context:c], b = [_right expressionValueWithObject:o context:c]; if (_modifier == NSDirectPredicateModifier) return compare(a, b, _type, _options);
  BOOL any = _modifier == NSAnyPredicateModifier; for (id x in list(a)) if (compare(x, b, _type, _options) == any) return any;
  return !any;
}
- (id)predicateWithSubstitutionVariables:(NSDictionary *)v { return [NSComparisonPredicate predicateWithLeftExpression:[_left _with:v] rightExpression:[_right _with:v] modifier:_modifier type:_type options:_options]; }
- (NSString *)predicateFormat {
  static const char *names[] = {"<", "<=", ">", ">=", "==", "!=", "MATCHES", "LIKE", "BEGINSWITH", "ENDSWITH", "IN"}; const char *n = _type < 11 ? names[_type] : _type == NSContainsPredicateOperatorType ? "CONTAINS" : "BETWEEN";
  return [NSString stringWithFormat:@"%s%@ %s%s %@", _modifier == NSAnyPredicateModifier ? "ANY " : _modifier == NSAllPredicateModifier ? "ALL " : "", _left, n, _options & 3 ? (_options & 3) == 3 ? "[cd]" : _options & 1 ? "[c]" : "[d]" : "", _right];
}
@end

// ---- The language

typedef struct { NSString *text; NSUInteger at, length; va_list *values; NSArray *array; NSUInteger next; } Parser;
static void __attribute__((noreturn)) wrong(Parser *p) { _MXERaise(NSInvalidArgumentException, @"Unable to parse the format string \"%@\"", p->text); }
static unichar peek(Parser *p, NSUInteger k) { return p->at + k < p->length ? [p->text characterAtIndex:p->at + k] : 0; }
static void blank(Parser *p) { while (p->at < p->length && isspace(peek(p, 0) < 128 ? peek(p, 0) : 'x')) p->at++; }
static BOOL is_name(unichar c) { return c == '_' || c >= 128 || isalnum(c); }
static BOOL sign(Parser *p, const char *s) { blank(p); NSUInteger n = strlen(s); for (NSUInteger i = 0; i < n; i++) if (peek(p, i) != (unichar)s[i]) return NO; p->at += n; return YES; }
// A word of the language, in capital or small letters.
static BOOL word(Parser *p, const char *s) { blank(p); NSUInteger n = strlen(s); for (NSUInteger i = 0; i < n; i++) { unichar c = peek(p, i); if (c >= 128 || toupper(c) != s[i]) return NO; } if (is_name(peek(p, n))) return NO; p->at += n; return YES; }
static void need(Parser *p, const char *s) { if (!sign(p, s)) wrong(p); }
static NSString *name(Parser *p) { blank(p); if (peek(p, 0) == '#') p->at++; NSUInteger b = p->at; if (isdigit(peek(p, 0) < 128 ? peek(p, 0) : 'x')) wrong(p); while (is_name(peek(p, 0))) p->at++; if (b == p->at) wrong(p); return [p->text substringWithRange:NSMakeRange(b, p->at - b)]; }
static NSExpression *expression(Parser *p);
static NSPredicate *either(Parser *p);
static id from_array(Parser *p) { if (p->next >= [p->array count]) _MXERaise(NSInvalidArgumentException, @"Too few arguments for \"%@\"", p->text); return [p->array objectAtIndex:p->next++]; }
static NSExpression *argument(Parser *p) {
  unichar c = peek(p, 0); int wide = 0; while (c == 'l' || c == 'h' || c == 'z' || c == 'q') { wide += c == 'h' ? 0 : 1; p->at++; c = peek(p, 0); } p->at++;
  if (p->array) { id v = from_array(p); return c == 'K' ? [NSExpression expressionForKeyPath:v] : [NSExpression expressionForConstantValue:v]; }
  id v;
  switch (c) {
    case '@': v = va_arg(*p->values, id); break;
    case 'K': return [NSExpression expressionForKeyPath:va_arg(*p->values, id)];
    case 'd': case 'i': v = wide ? [NSNumber numberWithLongLong:va_arg(*p->values, long long)] : [NSNumber numberWithInt:va_arg(*p->values, int)]; break;
    case 'u': case 'x': case 'X': v = wide ? [NSNumber numberWithUnsignedLongLong:va_arg(*p->values, unsigned long long)] : [NSNumber numberWithUnsignedInt:va_arg(*p->values, unsigned)]; break;
    case 'f': case 'g': case 'e': v = [NSNumber numberWithDouble:va_arg(*p->values, double)]; break;
    case 's': v = [NSString stringWithUTF8String:va_arg(*p->values, const char *)]; break;
    case 'c': case 'C': v = [NSString stringWithFormat:@"%C", (unichar)va_arg(*p->values, int)]; break;
    default: wrong(p);
  }
  return [NSExpression expressionForConstantValue:v];
}
static NSArray *arguments(Parser *p, const char *close) { NSMutableArray *a = [NSMutableArray array]; if (sign(p, close)) return a; do [a addObject:expression(p)]; while (sign(p, ",")); need(p, close); return a; }
static NSExpression *atom(Parser *p) {
  blank(p); unichar c = peek(p, 0);
  if (c == '(') { p->at++; NSExpression *e = expression(p); need(p, ")"); return e; }
  if (c == '{') { p->at++; return [NSExpression expressionForAggregate:arguments(p, "}")]; }
  if (c == '%') { p->at++; return argument(p); }
  if (c == '$') { p->at++; return [NSExpression expressionForVariable:name(p)]; }
  if (c == '-') { p->at++; NSExpression *e = atom(p); id v = [e constantValue]; return [v isKindOfClass:[NSNumber class]] ? [NSExpression expressionForConstantValue:CFNumberIsFloatType((CFNumberRef)v) ? [NSNumber numberWithDouble:-[v doubleValue]] : [NSNumber numberWithLongLong:-[v longLongValue]]] : [NSExpression expressionForFunction:@"from:subtract:" arguments:[NSArray arrayWithObjects:[NSExpression expressionForConstantValue:[NSNumber numberWithInt:0]], e, nil]]; }
  if (c == '"' || c == '\'') {
    NSMutableString *s = [NSMutableString string]; p->at++;
    for (unichar d; (d = peek(p, 0)) != c; p->at++) { if (p->at >= p->length) wrong(p); if (d == '\\' && p->at + 1 < p->length) { p->at++; d = peek(p, 0); d = d == 'n' ? '\n' : d == 't' ? '\t' : d == 'r' ? '\r' : d; } [s appendFormat:@"%C", d]; }
    p->at++; return [NSExpression expressionForConstantValue:s];
  }
  if (c < 128 && (isdigit(c) || (c == '.' && isdigit(peek(p, 1) < 128 ? peek(p, 1) : 'x')))) {
    char b[80]; size_t n = 0; BOOL whole = YES, hex = c == '0' && (peek(p, 1) | 32) == 'x';
    for (unichar d; n < 78 && (d = peek(p, 0)) < 128 && d && (isxdigit(hex ? d : isdigit(d) ? d : 'x') || (hex && n == 1) || (!hex && (d == '.' || (d | 32) == 'e' || ((d == '+' || d == '-') && (b[n - 1] | 32) == 'e')))); p->at++) { if (!hex && !isdigit(d)) whole = NO; b[n++] = (char)d; }
    b[n] = 0; return [NSExpression expressionForConstantValue:whole ? [NSNumber numberWithLongLong:strtoll(b, NULL, 0 + (hex ? 16 : 10))] : [NSNumber numberWithDouble:strtod(b, NULL)]];
  }
  if (c == '@') { p->at++; return [NSExpression expressionForKeyPath:[@"@" stringByAppendingString:name(p)]]; }
  if (word(p, "SELF")) return [NSExpression expressionForEvaluatedObject];
  if (word(p, "TRUE") || word(p, "YES")) return [NSExpression expressionForConstantValue:[NSNumber numberWithBool:YES]];
  if (word(p, "FALSE") || word(p, "NO")) return [NSExpression expressionForConstantValue:[NSNumber numberWithBool:NO]];
  if (word(p, "NIL") || word(p, "NULL")) return [NSExpression expressionForConstantValue:nil];
  NSUInteger start = p->at;
  if (word(p, "SUBQUERY")) { need(p, "("); NSExpression *all = expression(p); need(p, ","); need(p, "$"); NSExpression *v = [NSExpression expressionForVariable:name(p)]; need(p, ","); NSPredicate *q = either(p); need(p, ")"); return make(NSSubqueryExpressionType, nil, all, [NSArray arrayWithObjects:v, q, nil]); }
  if (word(p, "CAST")) { need(p, "("); return [NSExpression expressionForFunction:@"castObject:toType:" arguments:arguments(p, ")")]; }
  p->at = start; NSString *n = name(p); if (!sign(p, "(")) return [NSExpression expressionForKeyPath:n];
  NSArray *a = arguments(p, ")"); if ([n rangeOfString:@":"].length) return [NSExpression expressionForFunction:n arguments:a];
  if ([n isEqualToString:@"modulus"]) n = @"modulus:by:"; else if ([a count]) n = [n stringByAppendingString:@":"];
  return [NSExpression expressionForFunction:n arguments:a];
}
static NSExpression *postfix(Parser *p) {
  NSExpression *e = atom(p);
  for (;;) {
    if (peek(p, 0) == '.') { p->at++; BOOL at = peek(p, 0) == '@'; if (at) p->at++; NSString *k = name(p); if (at) k = [@"@" stringByAppendingString:k]; if ([e expressionType] == NSKeyPathExpressionType) e = make(NSKeyPathExpressionType, [NSString stringWithFormat:@"%@.%@", [e keyPath], k], [e operand], nil); else e = make(NSKeyPathExpressionType, k, [e expressionType] == NSEvaluatedObjectExpressionType ? nil : e, nil); }
    else if (sign(p, "[")) { NSExpression *i = word(p, "FIRST") ? [NSExpression expressionForConstantValue:@"FIRST"] : word(p, "LAST") ? [NSExpression expressionForConstantValue:@"LAST"] : word(p, "SIZE") ? [NSExpression expressionForConstantValue:@"SIZE"] : expression(p); need(p, "]"); e = [NSExpression expressionForFunction:@"objectFrom:withIndex:" arguments:[NSArray arrayWithObjects:e, i, nil]]; }
    else return e;
  }
}
static NSExpression *two(NSString *f, NSExpression *a, NSExpression *b) { return [NSExpression expressionForFunction:f arguments:[NSArray arrayWithObjects:a, b, nil]]; }
static NSExpression *power(Parser *p) { NSExpression *e = postfix(p); return sign(p, "**") ? two(@"raise:toPower:", e, power(p)) : e; }
static NSExpression *product(Parser *p) { NSExpression *e = power(p); for (;;) if (sign(p, "*")) e = two(@"multiply:by:", e, power(p)); else if (sign(p, "/")) e = two(@"divide:by:", e, power(p)); else return e; }
static NSExpression *expression(Parser *p) { NSExpression *e = product(p); for (;;) if (sign(p, "+")) e = two(@"add:to:", e, product(p)); else if (sign(p, "-")) e = two(@"from:subtract:", e, product(p)); else return e; }
static NSPredicate *comparison(Parser *p) {
  NSComparisonPredicateModifier m = NSDirectPredicateModifier; BOOL none = NO;
  if (word(p, "ANY") || word(p, "SOME")) m = NSAnyPredicateModifier; else if (word(p, "ALL")) m = NSAllPredicateModifier; else if (word(p, "NONE")) { m = NSAnyPredicateModifier; none = YES; }
  NSExpression *l = expression(p); NSPredicateOperatorType t;
  if (sign(p, "==")) t = NSEqualToPredicateOperatorType; else if (sign(p, "=<") || sign(p, "<=")) t = NSLessThanOrEqualToPredicateOperatorType; else if (sign(p, "=>") || sign(p, ">=")) t = NSGreaterThanOrEqualToPredicateOperatorType;
  else if (sign(p, "=")) t = NSEqualToPredicateOperatorType; else if (sign(p, "!=") || sign(p, "<>")) t = NSNotEqualToPredicateOperatorType; else if (sign(p, "<")) t = NSLessThanPredicateOperatorType; else if (sign(p, ">")) t = NSGreaterThanPredicateOperatorType;
  else if (word(p, "MATCHES")) t = NSMatchesPredicateOperatorType; else if (word(p, "LIKE")) t = NSLikePredicateOperatorType; else if (word(p, "BEGINSWITH")) t = NSBeginsWithPredicateOperatorType; else if (word(p, "ENDSWITH")) t = NSEndsWithPredicateOperatorType;
  else if (word(p, "IN")) t = NSInPredicateOperatorType; else if (word(p, "CONTAINS")) t = NSContainsPredicateOperatorType; else if (word(p, "BETWEEN")) t = NSBetweenPredicateOperatorType; else wrong(p);
  NSUInteger o = 0; if (sign(p, "[")) { for (unichar c; (c = peek(p, 0)) != ']'; p->at++) { if ((c | 32) == 'c') o |= 1; else if ((c | 32) == 'd') o |= 2; else if ((c | 32) == 'n' || (c | 32) == 'l') o |= 4; else wrong(p); } p->at++; }
  NSPredicate *r = [NSComparisonPredicate predicateWithLeftExpression:l rightExpression:expression(p) modifier:m type:t options:o]; return none ? [NSCompoundPredicate notPredicateWithSubpredicate:r] : r;
}
static NSPredicate *single(Parser *p) {
  if (word(p, "NOT") || (peek(p, 1) != '=' && sign(p, "!"))) return [NSCompoundPredicate notPredicateWithSubpredicate:single(p)];
  if (word(p, "TRUEPREDICATE")) return [NSPredicate predicateWithValue:YES];
  if (word(p, "FALSEPREDICATE")) return [NSPredicate predicateWithValue:NO];
  // An argument can be a whole predicate.
  blank(p); if (p->array && peek(p, 0) == '%' && peek(p, 1) == '@' && p->next < [p->array count] && [[p->array objectAtIndex:p->next] isKindOfClass:[NSPredicate class]]) { p->at += 2; return from_array(p); }
  if (peek(p, 0) == '(') {
    // It begins a group of predicates, or an expression like `(a + b) < 3`.
    NSUInteger at = p->at, next = p->next; va_list saved; if (p->values) va_copy(saved, *p->values);
    p->at++; NSPredicate *r = nil; @try { r = either(p); if (!sign(p, ")")) r = nil; } @catch (NSException *e) { r = nil; }
    if (r) { if (p->values) va_end(saved); return r; }
    p->at = at; p->next = next; if (p->values) { va_end(*p->values); va_copy(*p->values, saved); va_end(saved); }
  }
  return comparison(p);
}
static NSPredicate *both(Parser *p) { NSPredicate *f = single(p); NSMutableArray *a = [NSMutableArray arrayWithObject:f]; while (word(p, "AND") || sign(p, "&&")) [a addObject:single(p)]; return [a count] == 1 ? f : [NSCompoundPredicate andPredicateWithSubpredicates:a]; }
static NSPredicate *either(Parser *p) { NSPredicate *f = both(p); NSMutableArray *a = [NSMutableArray arrayWithObject:f]; while (word(p, "OR") || sign(p, "||")) [a addObject:both(p)]; return [a count] == 1 ? f : [NSCompoundPredicate orPredicateWithSubpredicates:a]; }
static NSPredicate *parse(NSString *f, va_list *v, NSArray *a) { Parser p = {f, 0, [f length], v, a, 0}; NSPredicate *r = either(&p); blank(&p); if (p.at < p.length) wrong(&p); return r; }
@implementation NSExpression (MXEFormat)
+ (NSExpression *)expressionWithFormat:(NSString *)f, ... { va_list v; va_start(v, f); Parser p = {f, 0, [f length], &v, nil, 0}; @try { NSExpression *e = expression(&p); blank(&p); if (p.at < p.length) wrong(&p); return e; } @finally { va_end(v); } }
@end

@implementation NSArray (NSPredicateSupport)
- (NSArray *)filteredArrayUsingPredicate:(NSPredicate *)p { NSMutableArray *a = [NSMutableArray array]; for (id o in self) if ([p evaluateWithObject:o]) [a addObject:o]; return a; }
@end
@implementation NSMutableArray (NSPredicateSupport)
- (void)filterUsingPredicate:(NSPredicate *)p { [self setArray:[self filteredArrayUsingPredicate:p]]; }
@end
@implementation NSSet (NSPredicateSupport)
- (NSSet *)filteredSetUsingPredicate:(NSPredicate *)p { NSMutableSet *a = [NSMutableSet set]; for (id o in self) if ([p evaluateWithObject:o]) [a addObject:o]; return a; }
@end
@implementation NSMutableSet (NSPredicateSupport)
- (void)filterUsingPredicate:(NSPredicate *)p { [self setSet:[self filteredSetUsingPredicate:p]]; }
@end

@implementation NSString (NSLikePatterns)
- (BOOL)isLike:(NSString *)p { return p && like(self, p); }
- (BOOL)isCaseInsensitiveLike:(NSString *)p { return p && like(fold(self, NSCaseInsensitivePredicateOption), fold(p, NSCaseInsensitivePredicateOption)); }
@end
