// What all objects share: their description, the classes of CoreFoundation's
// types, exceptions and messages to methods that do not exist.
#include "private.h"
#include "coding.h"
#import "invocation.h"
#include <dlfcn.h>
#include <objc/objc-exception.h>
#include <unistd.h>

#define NAME(n) NSString *const n = @#n;
NAME(NSGenericException) NAME(NSRangeException) NAME(NSInvalidArgumentException) NAME(NSInternalInconsistencyException) NAME(NSMallocException) NAME(NSObjectInaccessibleException)
NAME(NSObjectNotAvailableException) NAME(NSDestinationInvalidException) NAME(NSPortTimeoutException) NAME(NSInvalidSendPortException) NAME(NSInvalidReceivePortException)
NAME(NSPortSendException) NAME(NSPortReceiveException) NAME(NSOldStyleException) NAME(NSParseErrorException) NAME(NSCharacterConversionException) NAME(NSFileHandleOperationException)
NAME(NSInconsistentArchiveException)
NSString *const NSUndefinedKeyException = @"NSUnknownKeyException";

// ---- objects of CoreFoundation without a class of their own

@interface __NSCFType : NSObject
@end
@implementation __NSCFType
CF_OBJECT
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (BOOL)isEqual:(id)o { return o && _CFNonObjCEqual((CFTypeRef)self, (CFTypeRef)o); }
- (NSString *)description { return [(id)CFCopyDescription((CFTypeRef)self) autorelease]; }
@end

@implementation NSNull
+ (NSNull *)null { return (NSNull *)kCFNull; }
+ (id)allocWithZone:(NSZone *)z { return (id)kCFNull; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return self; }
- (id)initWithCoder:(NSCoder *)c { return self; }
- (void)encodeWithCoder:(NSCoder *)c {}
- (id)copyWithZone:(NSZone *)z { return self; }
- (NSString *)description { return @"<null>"; }
- (BOOL)isEqual:(id)o { return o == self; }
- (NSUInteger)hash { return (NSUInteger)self; }
CF_OBJECT
@end

// Called once when CoreFoundation starts. The numbers are those of
// CFRuntime_Internal.h.
PRIVATE void _MXEBridgeClasses(uintptr_t *table, CFIndex count) {
  static const struct { int type; const char *name; } classes[] = {{7, "__NSCFString"}, {16, "NSNull"}, {17, "__NSCFSet"}, {18, "__NSCFDictionary"}, {19, "__NSCFArray"}, {20, "__NSCFData"}, {21, "__NSCFBoolean"},
    {22, "__NSCFNumber"}, {27, "__NSCFError"}, {29, "__NSCFURL"}, {38, "__NSCFInputStream"}, {39, "__NSCFOutputStream"}, {42, "__NSCFDate"}, {47, "__NSCFTimer"}, {48, "__NSCFTimeZone"}, {49, "__NSCFCalendar"}, {55, "__NSCFLocale"}};
  uintptr_t other = (uintptr_t)[__NSCFType class];
  for (CFIndex i = 0; i < count; i++) table[i] = other;
  for (size_t i = 0; i < sizeof classes / sizeof *classes; i++) { Class c = objc_lookUpClass(classes[i].name); if (c) table[classes[i].type] = (uintptr_t)c; }
}
FOUNDATION_EXPORT uintptr_t _CFAutoreleasePoolPush(void) { return (uintptr_t)objc_autoreleasePoolPush(); }
FOUNDATION_EXPORT void _CFAutoreleasePoolPop(uintptr_t p) { objc_autoreleasePoolPop((void *)p); }

// ---- NSObject

@interface NSObject (MXEObject)
@end
@implementation NSObject (NSFoundation)
+ (NSString *)className { return NSStringFromClass(self); }
- (NSString *)className { return NSStringFromClass([self class]); }
- (id)replacementObjectForCoder:(NSCoder *)c { return self; }
- (id)awakeAfterUsingCoder:(NSCoder *)c { return self; }
- (Class)classForCoder { return [self class]; }
- (Class)classForKeyedArchiver { return [self classForCoder]; }
+ (NSString *)description { return NSStringFromClass(self); }
- (NSString *)description { return [NSString stringWithFormat:@"<%s: %p>", object_getClassName(self), self]; }
- (CFTypeID)_cfTypeID { return CFTypeGetTypeID(); }
+ (void)doesNotRecognizeSelector:(SEL)s { _MXERaise(NSInvalidArgumentException, @"+[%s %s]: unrecognized selector sent to class %p", class_getName(self), sel_getName(s), self); }
- (void)doesNotRecognizeSelector:(SEL)s { _MXERaise(NSInvalidArgumentException, @"-[%s %s]: unrecognized selector sent to instance %p", object_getClassName(self), sel_getName(s), self); }
// To look for everything that a program needs in one run: MXE_TOLERANT=1 names missing methods and goes on with nil.
static BOOL tolerant(void) { static int y = -1; if (y < 0) y = getenv("MXE_TOLERANT") != NULL; return y; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { Method m = class_getInstanceMethod(object_getClass(self), s); return m ? [NSMethodSignature signatureWithObjCTypes:method_getTypeEncoding(m)] : tolerant() ? [NSMethodSignature signatureWithObjCTypes:"@@:"] : nil; }
+ (NSMethodSignature *)methodSignatureForSelector:(SEL)s { Method m = class_getClassMethod(self, s); return m ? [NSMethodSignature signatureWithObjCTypes:method_getTypeEncoding(m)] : tolerant() ? [NSMethodSignature signatureWithObjCTypes:"@@:"] : nil; }
+ (NSMethodSignature *)instanceMethodSignatureForSelector:(SEL)s { Method m = class_getInstanceMethod(self, s); return m ? [NSMethodSignature signatureWithObjCTypes:method_getTypeEncoding(m)] : nil; }
- (void)forwardInvocation:(NSInvocation *)i { if (tolerant()) { fprintf(stderr, "mxe: no method %c[%s %s]\n", class_isMetaClass(object_getClass(self)) ? '+' : '-', class_getName([self class]), sel_getName([i selector])); id none = nil; [i setReturnValue:&none]; return; } [self doesNotRecognizeSelector:[i selector]]; }
@end

id NSAllocateObject(Class c, NSUInteger extra, NSZone *z) { return class_createInstance(c, extra); }
void NSDeallocateObject(id o) { object_dispose(o); }
NSZone *NSDefaultMallocZone(void) { return (NSZone *)malloc_default_zone(); }
NSString *NSStringFromClass(Class c) { return c ? [NSString stringWithUTF8String:class_getName(c)] : nil; }
Class NSClassFromString(NSString *s) { return s ? objc_lookUpClass([s UTF8String]) : Nil; }
NSString *NSStringFromSelector(SEL s) { return s ? [NSString stringWithUTF8String:sel_getName(s)] : nil; }
SEL NSSelectorFromString(NSString *s) { return s ? sel_registerName([s UTF8String]) : NULL; }
NSString *NSStringFromProtocol(Protocol *p) { return p ? [NSString stringWithUTF8String:protocol_getName(p)] : nil; }
Protocol *NSProtocolFromString(NSString *s) { return s ? objc_getProtocol([s UTF8String]) : nil; }
NSString *NSStringFromRange(NSRange r) { return [NSString stringWithFormat:@"{%lu, %lu}", (unsigned long)r.location, (unsigned long)r.length]; }
NSRange NSRangeFromString(NSString *s) {
  unsigned long v[2] = {0, 0}; const char *p = [s UTF8String];
  for (int i = 0; p && i < 2; i++) { while (*p && (*p < '0' || *p > '9')) p++; char *e; v[i] = strtoul(p, &e, 10); p = e; }
  return NSMakeRange(v[0], v[1]);
}
NSRange NSUnionRange(NSRange a, NSRange b) { NSUInteger s = MIN(a.location, b.location); return NSMakeRange(s, MAX(NSMaxRange(a), NSMaxRange(b)) - s); }
NSRange NSIntersectionRange(NSRange a, NSRange b) { NSUInteger s = MAX(a.location, b.location), e = MIN(NSMaxRange(a), NSMaxRange(b)); return s < e ? NSMakeRange(s, e - s) : NSMakeRange(0, 0); }
void NSLogv(NSString *format, va_list a) { CFStringRef s = CFStringCreateWithFormatAndArguments(DEFAULT, NULL, (CFStringRef)format, a); if (s) { CFLog1(kCFLogLevelNotice, s); CFRelease(s); } }
void NSLog(NSString *format, ...) { va_list a; va_start(a, format); NSLogv(format, a); va_end(a); }

// ---- NSEnumerator

@implementation NSEnumerator
- (id)nextObject { return nil; }
- (NSArray *)allObjects { NSMutableArray *all = [NSMutableArray array]; for (id o; (o = [self nextObject]);) [all addObject:o]; return all; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)buffer count:(NSUInteger)n {
  NSUInteger i = 0;
  s->state = 1; s->mutationsPtr = &s->extra[0]; s->itemsPtr = buffer;
  for (id o; i < n && (o = [self nextObject]);) buffer[i++] = o;
  return i;
}
@end

// ---- exceptions

FOUNDATION_EXPORT int backtrace(void **, int);
FOUNDATION_EXPORT char **backtrace_symbols(void *const *, int);
static NSUncaughtExceptionHandler *uncaught;
// Where it was thrown. Otherwise nobody can tell which part of a large program failed.
static void tell_stack(NSArray *a) {
  void *p[128]; int n = 0; for (NSNumber *v in a) if (n < 128) p[n++] = (void *)[v unsignedLongValue];
  char **s = n ? backtrace_symbols(p, n) : NULL; if (!s) return;
  fprintf(stderr, "*** First throw call stack:\n"); for (int i = 0; i < n; i++) fprintf(stderr, "%s\n", s[i]);
  free(s);
}
static void report(id e) {
  if (![e isKindOfClass:[NSException class]]) { fprintf(stderr, "*** Terminating app due to uncaught exception of class '%s'\n", object_getClassName(e)); return; }
  if (uncaught) uncaught(e);
  fprintf(stderr, "*** Terminating app due to uncaught exception '%s', reason: '%s'\n", [[e name] UTF8String], [[e reason] UTF8String]);
  tell_stack([e callStackReturnAddresses]);
}
NSUncaughtExceptionHandler *NSGetUncaughtExceptionHandler(void) { return uncaught; }
void NSSetUncaughtExceptionHandler(NSUncaughtExceptionHandler *h) { uncaught = h; }
@implementation NSException
@synthesize name = _name, reason = _reason, userInfo = _userInfo;
+ (BOOL)supportsSecureCoding { return YES; }
+ (NSException *)exceptionWithName:(NSString *)n reason:(NSString *)r userInfo:(NSDictionary *)i { return [[[self alloc] initWithName:n reason:r userInfo:i] autorelease]; }
- (id)initWithName:(NSString *)n reason:(NSString *)r userInfo:(NSDictionary *)i { if ((self = [super init])) { _name = [n copy]; _reason = [r copy]; _userInfo = [i copy]; } return self; }
- (id)initWithCoder:(NSCoder *)c { return [self initWithName:DECODE(c, NSString, @"NS.name") reason:DECODE(c, NSString, @"NS.reason") userInfo:[c decodePropertyListForKey:@"NS.userinfo"]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_name forKey:@"NS.name"]; [c encodeObject:_reason forKey:@"NS.reason"]; [c encodeObject:_userInfo forKey:@"NS.userinfo"]; }
- (void)dealloc { [_name release]; [_reason release]; [_userInfo release]; [_stack release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)raise { objc_exception_throw(self); }
+ (void)raise:(NSString *)n format:(NSString *)f arguments:(va_list)a { [[self exceptionWithName:n reason:[[[NSString alloc] initWithFormat:f arguments:a] autorelease] userInfo:nil] raise]; }
+ (void)raise:(NSString *)n format:(NSString *)f, ... { COLLECT_FORMAT(f, text); [[self exceptionWithName:n reason:text userInfo:nil] raise]; }
- (NSArray *)callStackReturnAddresses { return _stack ? _stack : [NSArray array]; }
- (NSArray *)callStackSymbols {
  NSMutableArray *out = [NSMutableArray array];
  for (NSNumber *n in [self callStackReturnAddresses]) {
    Dl_info i; void *p = (void *)[n unsignedLongValue]; bool known = dladdr(p, &i) && i.dli_sname;
    [out addObject:[NSString stringWithFormat:@"%-4lu %p %s + %ld", (unsigned long)[out count], p, known ? i.dli_sname : "?", known ? (long)((char *)p - (char *)i.dli_saddr) : 0]];
  }
  return out;
}
- (void)_keepStack {
  if (_stack) return;
  // Along the frame pointers; Mach-O code always has them.
  NSMutableArray *a = [[NSMutableArray alloc] init]; void **frame = __builtin_frame_address(0);
  for (int i = 0; i < 128 && frame && !((uintptr_t)frame & 7) && frame[1]; i++) { [a addObject:[NSNumber numberWithUnsignedLong:(unsigned long)frame[1]]]; if ((void **)*frame <= frame) break; frame = (void **)*frame; }
  _stack = a;
}
- (NSString *)description { return _reason ? _reason : _name; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSException class]] && [_name isEqual:[o name]] && (_reason == [o reason] || [_reason isEqual:[o reason]]) && (_userInfo == [o userInfo] || [_userInfo isEqual:[o userInfo]])); }
- (NSUInteger)hash { return [_name hash]; }
@end
static id prepare(id e) { if ([e isKindOfClass:[NSException class]]) [e _keepStack]; return e; }
void _MXERaise(NSString *name, NSString *format, ...) { COLLECT_FORMAT(format, text); objc_exception_throw([NSException exceptionWithName:name reason:text userInfo:nil]); __builtin_unreachable(); }
void _MXEAbstract(id self, SEL s) { _MXERaise(NSInvalidArgumentException, @"*** -%s cannot be sent to an abstract object of class %s: Create a concrete instance!", sel_getName(s), object_getClassName(self)); }

@implementation NSAssertionHandler
+ (NSAssertionHandler *)currentHandler { static NSAssertionHandler *h; static dispatch_once_t once; dispatch_once(&once, ^{ h = [[self alloc] init]; }); return h; }
- (void)handleFailureInMethod:(SEL)s object:(id)o file:(NSString *)f lineNumber:(NSInteger)l description:(NSString *)d, ... {
  COLLECT_FORMAT(d, text);
  NSLog(@"*** Assertion failure in %c[%s %s], %@:%ld", object_isClass(o) ? '+' : '-', object_isClass(o) ? class_getName(o) : object_getClassName(o), sel_getName(s), f, (long)l);
  [[NSException exceptionWithName:NSInternalInconsistencyException reason:text userInfo:nil] raise];
}
- (void)handleFailureInFunction:(NSString *)n file:(NSString *)f lineNumber:(NSInteger)l description:(NSString *)d, ... {
  COLLECT_FORMAT(d, text);
  NSLog(@"*** Assertion failure in %@, %@:%ld", n, f, (long)l);
  [[NSException exceptionWithName:NSInternalInconsistencyException reason:text userInfo:nil] raise];
}
@end

// ---- types of arguments

static const char *skip_qualifiers(const char *t) { while (*t && strchr("rnNoORVA|", *t)) t++; return t; }
// Where a type ends; reports each simple part with its offset.
typedef void (^Part)(char type, NSUInteger offset, NSUInteger size);
static const char *measure(const char *t, NSUInteger at, NSUInteger *size, NSUInteger *align, Part part) {
  t = skip_qualifiers(t);
  NSUInteger s = 0, a = 1;
  switch (*t) {
  case 'c': case 'C': case 'B': s = a = 1; break;
  case 's': case 'S': s = a = 2; break;
  case 'i': case 'I': case 'l': case 'L': case 'f': s = a = 4; break;
  case 'q': case 'Q': case 'd': case '*': case '#': case ':': case '?': s = a = 8; break;
  case 't': case 'T': s = a = 16; break;
  case 'D': s = a = sizeof(long double); break;
  case 'v': break;
  case '@':
    s = a = 8;
    if (t[1] == '?') { t++; if (t[1] == '<') { int d = 0; do { t++; d += *t == '<' ? 1 : *t == '>' ? -1 : 0; } while (d && *t); } }
    else if (t[1] == '"') { t = strchr(t + 2, '"'); if (!t) t = ""; }
    if (part) part('@', at, 8);
    *size = s; *align = a; return *t ? t + 1 : t;
  case '^': { NSUInteger x, y; t = measure(t + 1, 0, &x, &y, nil); *size = *align = 8; if (part) part('^', at, 8); return t; }
  case 'b': { NSUInteger bits = strtoul(t + 1, (char **)&t, 10); *size = (bits + 7) / 8; *align = 1; if (part) part('I', at, *size); return t; }
  case '[': {
    NSUInteger n = strtoul(t + 1, (char **)&t, 10), x = 0, y = 1; const char *e = measure(t, at, &x, &y, nil);
    for (NSUInteger i = 0; part && i < n; i++) measure(t, at + i * x, &x, &y, part);
    *size = n * x; *align = y; return *e == ']' ? e + 1 : e;
  }
  case '{': case '(': {
    char open = *t, close = open == '{' ? '}' : ')';
    const char *p = t + 1; while (*p && *p != '=' && *p != close) p++;
    if (*p == '=') p++;
    while (*p && *p != close) {
      if (*p == '"') { p = strchr(p + 1, '"'); if (!p) { p = ""; break; } p++; }
      NSUInteger x, y; measure(p, 0, &x, &y, nil);
      NSUInteger o = open == '{' ? (s + y - 1) / y * y : 0;
      p = measure(p, at + o, &x, &y, part);
      s = MAX(s, o + x); a = MAX(a, y);
    }
    *size = (s + a - 1) / a * a; *align = a; return *p ? p + 1 : p;
  }
  default: if (!*t) { *size = 0; *align = 1; return t; }
  }
  if (part && s) part(*t, at, s);
  *size = s; *align = a; return t + 1;
}
const char *NSGetSizeAndAlignment(const char *t, NSUInteger *size, NSUInteger *align) {
  NSUInteger s, a; t = measure(t, 0, &s, &a, nil); while (*t >= '0' && *t <= '9') t++;
  if (size) *size = s; if (align) *align = a; return t;
}

#if defined(__aarch64__)
// How a value travels on ARM64. i: up to two general registers, f: one to four
// numbers of the same kind in a vector register each, r: a pointer to it,
// m: on the stack. A result of kind r goes where X8 points.
typedef struct { NSUInteger size, align; char kind; int first, count, part; NSUInteger offset; char *type; } Place;
typedef struct { NSUInteger count, stack, copies; Place result, arguments[]; } Layout;
static Place classify(const char *t) {
  __block Place p; memset(&p, 0, sizeof p); __block char same = 0; __block BOOL mixed = NO;
  measure(t, 0, &p.size, &p.align, ^(char c, NSUInteger at, NSUInteger size) {
    if (c == 'D') c = 'd'; if ((c != 'f' && c != 'd') || (same && c != same)) mixed = YES;
    same = c; p.part = (int)size; p.count = (int)((at + size) / size);
  });
  if (!p.size) return p;
  if (!mixed && p.count <= 4) p.kind = 'f'; else if (p.size <= 16) { p.kind = 'i'; p.count = (int)(p.size + 7) / 8; } else p.kind = 'r';
  return p;
}
typedef struct { uint64_t integer[9], words; double sse[8][2]; uint64_t *stack; void *function; } Frame;
#define ANSWER(f) (f)->integer[0]
static void arrange(Layout *l, Place *p, int *integers, int *vectors) {
  if (p->kind == 'f' && *vectors + p->count <= 8) { p->first = *vectors; *vectors += p->count; return; }
  int words = p->kind == 'r' ? 1 : p->count;
  if (p->kind == 'r') { p->offset = l->copies; l->copies += (p->size + 15) & ~15ul; }
  if (p->kind != 'f' && *integers + words <= 8) { p->first = *integers; *integers += words; return; }
  // Small values share a word on the stack.
  NSUInteger size = p->kind == 'r' ? 8 : p->size, align = p->kind == 'r' ? 8 : MAX(p->align, 1ul);
  if (p->kind == 'f') *vectors = 8; else { *integers = 8; char c = *skip_qualifiers(p->type); if (c == '{' || c == '(' || c == '[') { size = (size + 7) & ~7ul; align = MAX(align, 8ul); } }
  l->stack = (l->stack + align - 1) / align * align;
  p->first = -1; if (p->kind != 'r') p->kind = 'm', p->offset = l->stack; else p->count = (int)l->stack;
  l->stack += size;
}
#else
// How a value travels on x86-64: in up to two registers or in memory.
typedef struct { NSUInteger size, align; char kind[2]; /* i: integer, f: SSE, x: x87, m: memory */ int first[2]; NSUInteger offset; char *type; } Place;
typedef struct { NSUInteger count, stack; Place result, arguments[]; } Layout;
static Place classify(const char *t) {
  __block Place p; memset(&p, 0, sizeof p);
  measure(t, 0, &p.size, &p.align, nil);
  if (p.size > 16) {
    p.kind[0] = 'm';
    return p;
  }
  measure(t, 0, &p.size, &p.align, ^(char c, NSUInteger at, NSUInteger size) {
    int i = at >= 8;
    if (c == 'D') { p.kind[0] = p.kind[1] = 'x'; return; }
    char k = c == 'f' || c == 'd' ? 'f' : 'i';
    if (p.kind[i] != 'i') p.kind[i] = k;
    if (size == 16) p.kind[1] = k;
  });
  return p;
}
typedef struct { uint64_t integer[6]; double sse[8][2]; uint64_t vectors; uint64_t *stack; uint64_t words; uint64_t rax, rdx; double xmm[2][2]; long double x87; uint64_t wants_x87; void *function; } Frame;
#define ANSWER(f) (f)->rax
static void arrange(Layout *l, Place *p, int *integers, int *sse) {
  int needs_i = (p->kind[0] == 'i') + (p->kind[1] == 'i'), needs_f = (p->kind[0] == 'f') + (p->kind[1] == 'f');
  if (p->kind[0] == 'x' || p->kind[0] == 'm' || *integers + needs_i > 6 || *sse + needs_f > 8) {
    p->kind[0] = 'm'; if (p->align > 8) l->stack = (l->stack + 15) & ~15ul;
    p->offset = l->stack; l->stack += (MAX(p->size, 8ul) + 7) & ~7ul;
  } else for (int k = 0; k < 2; k++) p->first[k] = p->kind[k] == 'i' ? (*integers)++ : p->kind[k] == 'f' ? (*sse)++ : 0;
}
#endif
FOUNDATION_EXPORT void _MXEInvoke(Frame *f);

@implementation NSMethodSignature
+ (NSMethodSignature *)signatureWithObjCTypes:(const char *)types {
  if (!types) _MXERaise(NSInvalidArgumentException, @"+[NSMethodSignature signatureWithObjCTypes:]: types cannot be NULL");
  NSUInteger n = 0; for (const char *t = types; *t; n++) { const char *next = NSGetSizeAndAlignment(t, NULL, NULL); if (next == t) return nil; t = next; }
  if (!n) return nil;
  NSMethodSignature *s = [[[self alloc] init] autorelease]; s->_types = strdup(types);
  Layout *l = calloc(1, sizeof(Layout) + n * sizeof(Place)); s->_layout = l; l->count = n - 1;
  int integers = 0, sse = 0; NSUInteger i = 0;
  for (const char *t = types; *t; i++) {
    const char *next = NSGetSizeAndAlignment(t, NULL, NULL); Place p = classify(t);
    const char *e = next; while (e > t && e[-1] >= '0' && e[-1] <= '9') e--;
    if (*skip_qualifiers(t) == 'b') e = next;
    p.type = strndup(t, (size_t)(e - t));
#if defined(__aarch64__)
    if (i == 0) { l->result = p; t = next; continue; }
#else
    if (i == 0) { if (p.kind[0] == 'm') integers++; l->result = p; t = next; continue; }
#endif
    arrange(l, &p, &integers, &sse);
    l->arguments[i - 1] = p; t = next;
  }
  l->stack = (l->stack + 7) & ~7ul;
  return s;
}
- (void)dealloc { Layout *l = _layout; if (l) { free(l->result.type); for (NSUInteger i = 0; i < l->count; i++) free(l->arguments[i].type); free(l); } free(_types); [super dealloc]; }
- (Layout *)_layout { return _layout; }
- (NSString *)_types { return [NSString stringWithUTF8String:_types]; }
- (NSUInteger)numberOfArguments { return ((Layout *)_layout)->count; }
- (const char *)getArgumentTypeAtIndex:(NSUInteger)i { Layout *l = _layout; if (i >= l->count) OUT_OF_RANGE(i, l->count); return l->arguments[i].type; }
- (NSUInteger)frameLength { return ((Layout *)_layout)->stack + 224; }
- (BOOL)isOneway { return strchr(((Layout *)_layout)->result.type, 'V') != NULL; }
- (const char *)methodReturnType { return ((Layout *)_layout)->result.type; }
- (NSUInteger)methodReturnLength { return ((Layout *)_layout)->result.size; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSMethodSignature class]] && !strcmp(_types, ((NSMethodSignature *)o)->_types)); }
- (NSUInteger)hash { return [self numberOfArguments]; }
- (NSString *)description { return [NSString stringWithFormat:@"<NSMethodSignature: %p types=%s>", self, _types]; }
@end

@implementation NSInvocation
+ (NSInvocation *)invocationWithMethodSignature:(NSMethodSignature *)s { if (!s) _MXERaise(NSInvalidArgumentException, @"+[NSInvocation invocationWithMethodSignature:]: method signature argument cannot be nil"); return [[[self alloc] _initWithSignature:s frame:NULL] autorelease]; }
- (id)_initWithSignature:(NSMethodSignature *)s frame:(void *)old {
  Frame *from = old;
  if (!(self = [super init])) return nil;
  _signature = [s retain]; Layout *l = [s _layout];
#if defined(__aarch64__)
  Frame *f = calloc(1, sizeof(Frame) + l->stack + 32 + l->result.size + l->copies); _frame = f;
  uint64_t *stack = (uint64_t *)(f + 1); if (from) { *f = *from; memcpy(stack, from->stack, l->stack); }
  f->stack = stack; f->words = l->stack / 8;
  for (NSUInteger i = 0; i < l->count; i++) if (l->arguments[i].kind == 'r') { Place *p = &l->arguments[i]; void **at = [self _pointer:p], *copy = [self _copies] + p->offset; if (from) memcpy(copy, *at, p->size); *at = copy; }
#else
  Frame *f = calloc(1, sizeof(Frame) + l->stack + 16 + l->result.size); _frame = f;
  uint64_t *stack = (uint64_t *)(f + 1);
  if (from) { *f = *from; memcpy(stack, from->stack, l->stack); }
  f->stack = stack; f->words = l->stack / 8; f->vectors = 8;
  if (l->result.kind[0] == 'x') f->wants_x87 = 1; else f->wants_x87 = 0;
#endif
  return self;
}
- (void)dealloc {
  if (_retained) { Layout *l = [_signature _layout]; for (NSUInteger i = 0; i < l->count; i++) if (*skip_qualifiers(l->arguments[i].type) == '*') { char *t; [self getArgument:&t atIndex:(NSInteger)i]; free(t); } }
  [_kept release]; [_answer release]; [_signature release]; free(_frame); [super dealloc];
}
- (NSMethodSignature *)methodSignature { return _signature; }
- (char *)_result { Layout *l = [_signature _layout]; return (char *)((Frame *)_frame + 1) + ((l->stack + 15) & ~15ul); }
#if defined(__aarch64__)
// Copies of the large structures, and where the pointer to one travels.
- (char *)_copies { Layout *l = [_signature _layout]; return [self _result] + ((l->result.size + 15) & ~15ul); }
- (void **)_pointer:(Place *)p { Frame *f = _frame; return p->first < 0 ? (void **)((char *)f->stack + p->count) : (void **)&f->integer[p->first]; }
- (void)_move:(void *)value place:(Place *)p out:(BOOL)out {
  Frame *f = _frame; char *at = p->kind == 'm' ? (char *)f->stack + p->offset : p->kind == 'r' ? [self _copies] + p->offset : (char *)&f->integer[p->first];
  if (p->kind == 'f') { for (int k = 0; k < p->count; k++) { char *v = (char *)value + k * p->part; void *r = &f->sse[p->first + k]; if (out) memcpy(v, r, (size_t)p->part); else { memset(r, 0, 16); memcpy(r, v, (size_t)p->part); } } return; }
  if (out) { memcpy(value, at, p->size); return; }
  if (p->kind == 'i') { memset(at, 0, (size_t)p->count * 8); char c = *skip_qualifiers(p->type); if (c == 'c') { *(int64_t *)at = *(signed char *)value; return; } if (c == 's') { *(int64_t *)at = *(short *)value; return; } }
  memcpy(at, value, p->size);
}
#else
- (void)_move:(void *)value place:(Place *)p out:(BOOL)out {
  Frame *f = _frame;
  if (p->kind[0] == 'm') { char *at = (char *)f->stack + p->offset; if (out) memcpy(value, at, p->size); else memcpy(at, value, p->size); return; }
  for (int k = 0; k < 2 && p->size > (NSUInteger)k * 8; k++) {
    void *at = p->kind[k] == 'f' ? (void *)&f->sse[p->first[k]] : (void *)&f->integer[p->first[k]]; NSUInteger n = MIN(p->size - (NSUInteger)k * 8, 8ul); char *v = (char *)value + k * 8;
    if (out) { memcpy(v, at, n); continue; }
    uint64_t whole = 0; memcpy(&whole, v, n);
    if (p->size < 4) { char c = *skip_qualifiers(p->type); if (c == 'c') whole = (uint64_t)(int64_t)*(signed char *)v; else if (c == 's') whole = (uint64_t)(int64_t)*(short *)v; }
    memcpy(at, &whole, 8);
  }
}
#endif
- (void)getArgument:(void *)to atIndex:(NSInteger)i { Layout *l = [_signature _layout]; if ((NSUInteger)i >= l->count) OUT_OF_RANGE(i, l->count); [self _move:to place:&l->arguments[i] out:YES]; }
- (void)setArgument:(void *)from atIndex:(NSInteger)i {
  Layout *l = [_signature _layout]; if ((NSUInteger)i >= l->count) OUT_OF_RANGE(i, l->count);
  if (_retained) { char c = *skip_qualifiers(l->arguments[i].type); if (c == '@' && *(id *)from) [_kept addObject:*(id *)from]; else if (c == '*') { char *old, *n = *(char **)from ? strdup(*(char **)from) : NULL; [self getArgument:&old atIndex:i]; free(old); [self _move:&n place:&l->arguments[i] out:NO]; return; } }
  [self _move:from place:&l->arguments[i] out:NO];
}
- (void)retainArguments {
  if (_retained) return;
  Layout *l = [_signature _layout]; _kept = [[NSMutableArray alloc] init];
  for (NSUInteger i = 0; i < l->count; i++) {
    char c = *skip_qualifiers(l->arguments[i].type); void *v;
    if (c == '@') { [self getArgument:&v atIndex:(NSInteger)i]; if (l->arguments[i].type[1] == '?') { v = [[(id)v copy] autorelease]; [self setArgument:&v atIndex:(NSInteger)i]; } if (v) [_kept addObject:(id)v]; }
    else if (c == '*') { [self getArgument:&v atIndex:(NSInteger)i]; v = v ? strdup(v) : NULL; [self setArgument:&v atIndex:(NSInteger)i]; }
  }
  _retained = YES; [self _keepAnswer];
}
- (BOOL)argumentsRetained { return _retained; }
- (id)target { id t = nil; [self getArgument:&t atIndex:0]; return t; }
- (void)setTarget:(id)t { [self setArgument:&t atIndex:0]; }
- (SEL)selector { SEL s = NULL; [self getArgument:&s atIndex:1]; return s; }
- (void)setSelector:(SEL)s { [self setArgument:&s atIndex:1]; }
- (void)getReturnValue:(void *)to { memcpy(to, [self _result], [_signature methodReturnLength]); }
- (void)setReturnValue:(void *)from { memcpy([self _result], from, [_signature methodReturnLength]); [self _keepAnswer]; }
// With retained arguments the result also lives as long as the invocation.
- (void)_keepAnswer {
  if (!_retained || *skip_qualifiers([_signature methodReturnType]) != '@') return;
  id new = [*(id *)[self _result] retain], old = _answer; _answer = new; [old release];
}
- (void)invoke { [self invokeWithTarget:[self target]]; }
- (void)invokeWithTarget:(id)t {
  [self setTarget:t]; Frame *f = _frame; Place *r = &((Layout *)[_signature _layout])->result; char *to = [self _result];
  if (!t) { memset(to, 0, r->size); [self _keepAnswer]; return; }
#if defined(__aarch64__)
  f->integer[8] = (uint64_t)to; f->function = (void *)class_getMethodImplementation(object_getClass(t), [self selector]);
  Frame call = *f; _MXEInvoke(&call); // the arguments stay as they are
  if (r->kind == 'f') for (int k = 0; k < r->count; k++) memcpy(to + k * r->part, &call.sse[k], (size_t)r->part);
  else if (r->kind == 'i') memcpy(to, call.integer, r->size);
#else
  BOOL memory = r->kind[0] == 'm';
  if (memory) f->integer[0] = (uint64_t)to;
  f->function = (void *)(memory ? class_getMethodImplementation_stret(object_getClass(t), [self selector]) : class_getMethodImplementation(object_getClass(t), [self selector]));
  _MXEInvoke(f);
  if (memory) return;
  if (r->kind[0] == 'x') { memcpy(to, &f->x87, r->size); return; }
  uint64_t integers[2] = {f->rax, f->rdx}; int ni = 0, nf = 0;
  for (int k = 0; k < 2 && r->size > (NSUInteger)k * 8; k++) memcpy(to + k * 8, r->kind[k] == 'f' ? (void *)&f->xmm[nf++] : (void *)&integers[ni++], MIN(r->size - (NSUInteger)k * 8, 8ul));
#endif
  [self _keepAnswer];
}
// The answer to a message that was forwarded goes back into its registers.
- (void)_returnTo:(void *)to {
  Frame *f = to;
  Place *r = &((Layout *)[_signature _layout])->result; char *from = [self _result];
#if defined(__aarch64__)
  if (r->kind == 'f') for (int k = 0; k < r->count; k++) { memset(&f->sse[k], 0, 16); memcpy(&f->sse[k], from + k * r->part, (size_t)r->part); }
  else if (r->kind == 'r') memcpy((void *)f->integer[8], from, r->size);
  else { f->integer[0] = f->integer[1] = 0; memcpy(f->integer, from, r->size); }
#else
  f->wants_x87 = 0;
  if (r->kind[0] == 'm') { memcpy((void *)f->integer[0], from, r->size); f->rax = f->integer[0]; return; }
  if (r->kind[0] == 'x') { memcpy(&f->x87, from, r->size); f->wants_x87 = 1; return; }
  uint64_t integers[2] = {0, 0}; int ni = 0, nf = 0;
  for (int k = 0; k < 2 && r->size > (NSUInteger)k * 8; k++) memcpy(r->kind[k] == 'f' ? (void *)&f->xmm[nf++] : (void *)&integers[ni++], from + k * 8, MIN(r->size - (NSUInteger)k * 8, 8ul));
  f->rax = integers[0]; f->rdx = integers[1];
#endif
}
- (void)_callFunction:(void *)function of:(id)block {
  [self setArgument:&block atIndex:0];
  Frame call = *(Frame *)_frame;
  call.function = function;
  _MXEInvoke(&call);
}
- (NSString *)description { return [NSString stringWithFormat:@"<NSInvocation: %p> {%s}", self, sel_getName([self selector])]; }
@end

Class _MXEAnswerBlock;
BOOL (*_MXEBlockCalled)(id block, void *frame);
// The runtime comes here with a message that nobody has a method for.
PRIVATE void _MXEForward(Frame *f, int memory) {
  id self = (id)f->integer[memory];
  if (_MXEAnswerBlock && object_getClass(self) == _MXEAnswerBlock && _MXEBlockCalled(self, f)) return;
  SEL s = (SEL)f->integer[memory + 1];
  NSMethodSignature *m = class_respondsToSelector(object_getClass(self), @selector(methodSignatureForSelector:)) ? [self methodSignatureForSelector:s] : nil;
  if (!m) { if (class_respondsToSelector(object_getClass(self), @selector(doesNotRecognizeSelector:))) [self doesNotRecognizeSelector:s]; abort(); }
  // No pool here: results, also those that go out through pointers, belong to the pool of the caller.
  NSInvocation *i = [[NSInvocation alloc] _initWithSignature:m frame:f];
  @try { [self forwardInvocation:i]; [i _returnTo:f]; if (*skip_qualifiers([m methodReturnType]) == '@') [[(id)ANSWER(f) retain] autorelease]; }
  @finally { [i release]; }
}

@implementation NSProxy
+ (void)load {}
+ (void)initialize {}
+ (id)alloc { return class_createInstance(self, 0); }
+ (id)allocWithZone:(NSZone *)z { return class_createInstance(self, 0); }
+ (Class)class { return self; }
+ (id)self { return self; }
+ (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(object_getClass(self), s); }
+ (NSString *)description { return NSStringFromClass(self); }
- (void)dealloc { object_dispose(self); }
- (void)forwardInvocation:(NSInvocation *)i { _MXERaise(NSInvalidArgumentException, @"*** -[NSProxy forwardInvocation:] called!"); }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { _MXERaise(NSInvalidArgumentException, @"*** -[NSProxy methodSignatureForSelector:] called!"); }
- (NSString *)description { return [NSString stringWithFormat:@"<%s: %p>", object_getClassName(self), self]; }
- (NSString *)debugDescription { return [self description]; }
- (id)self { return self; }
- (BOOL)isProxy { return YES; }
- (BOOL)isEqual:(id)o { return self == o; }
- (NSUInteger)hash { return (NSUInteger)self; }
// A proxy names its own class; only the questions about kinds go on.
- (Class)class { return object_getClass(self); }
- (Class)superclass { return class_getSuperclass(object_getClass(self)); }
#define ASK(argument) NSMethodSignature *m = [self methodSignatureForSelector:_cmd]; NSInvocation *i = [NSInvocation invocationWithMethodSignature:m]; BOOL r = NO; [i setTarget:self]; [i setSelector:_cmd]; [i setArgument:&argument atIndex:2]; [self forwardInvocation:i]; [i getReturnValue:&r]; return r
- (BOOL)isKindOfClass:(Class)c { ASK(c); }
- (BOOL)isMemberOfClass:(Class)c { ASK(c); }
- (BOOL)conformsToProtocol:(Protocol *)p { ASK(p); }
- (BOOL)respondsToSelector:(SEL)s { ASK(s); }
- (id)performSelector:(SEL)s { return ((id (*)(id, SEL))objc_msgSend)(self, s); }
- (id)performSelector:(SEL)s withObject:(id)a { return ((id (*)(id, SEL, id))objc_msgSend)(self, s, a); }
- (id)performSelector:(SEL)s withObject:(id)a withObject:(id)b { return ((id (*)(id, SEL, id, id))objc_msgSend)(self, s, a, b); }
// The methods of the runtime for any object count its references.
- (id)retain { static IMP f; if (!f) f = class_getMethodImplementation([NSObject class], _cmd); return ((id (*)(id, SEL))f)(self, _cmd); }
- (oneway void)release { static IMP f; if (!f) f = class_getMethodImplementation([NSObject class], _cmd); ((void (*)(id, SEL))f)(self, _cmd); }
- (id)autorelease { static IMP f; if (!f) f = class_getMethodImplementation([NSObject class], _cmd); return ((id (*)(id, SEL))f)(self, _cmd); }
- (NSUInteger)retainCount { static IMP f; if (!f) f = class_getMethodImplementation([NSObject class], _cmd); return ((NSUInteger (*)(id, SEL))f)(self, _cmd); }
- (BOOL)allowsWeakReference { return YES; }
- (BOOL)retainWeakReference { static IMP f; if (!f) f = class_getMethodImplementation([NSObject class], _cmd); return ((BOOL (*)(id, SEL))f)(self, _cmd); }
- (NSZone *)zone { return NULL; }
@end

FOUNDATION_EXPORT void _MXEForwardEntry(void);
#if defined(__aarch64__)
#define _MXEForwardEntryStret _MXEForwardEntry
#else
FOUNDATION_EXPORT void _MXEForwardEntryStret(void);
#endif
static void changed(id c) { _MXERaise(NSGenericException, @"*** Collection <%s: %p> was mutated while being enumerated.", object_getClassName(c), c); }
__attribute__((constructor(101))) static void start(void) {
  objc_setForwardHandler((void *)_MXEForwardEntry, (void *)_MXEForwardEntryStret);
  objc_setExceptionPreprocessor(prepare); objc_setUncaughtExceptionHandler(report); objc_setEnumerationMutationHandler(changed);
}
