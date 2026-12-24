// NSProcessInfo, folders of the user, and geometry.
#include <ctype.h>
#import "../private.h"
#include <crt_externs.h>
#include <math.h>
#include <pwd.h>
#include <sys/sysctl.h>
#include <time.h>
#include <unistd.h>
#define AUTO(o) [(id)(o) autorelease]

NSNotificationName const NSProcessInfoThermalStateDidChangeNotification = @"NSProcessInfoThermalStateDidChangeNotification", NSProcessInfoPowerStateDidChangeNotification = @"NSProcessInfoPowerStateDidChangeNotification";
static NSString *file(const char *s) { return s ? AUTO(CFStringCreateWithFileSystemRepresentation(DEFAULT, s)) : nil; }
NSString *NSUserName(void) { struct passwd *p = getpwuid(geteuid()); const char *s = p ? p->pw_name : getenv("USER"); return s ? file(s) : @""; }
NSString *NSFullUserName(void) { struct passwd *p = getpwuid(geteuid()); return p && p->pw_gecos && *p->pw_gecos ? file(p->pw_gecos) : NSUserName(); }
NSString *NSHomeDirectoryForUser(NSString *u) { struct passwd *p = u ? getpwnam([u UTF8String]) : getpwuid(geteuid()); return p ? file(p->pw_dir) : nil; }
NSString *NSHomeDirectory(void) { CFURLRef u = CFCopyHomeDirectoryURL(); NSString *s = [(NSURL *)u path]; if (u) CFRelease(u); return s ? s : @"/"; }
NSString *NSTemporaryDirectory(void) { const char *t = getenv("TMPDIR"); NSString *s = t && *t == '/' ? file(t) : @"/tmp/"; return [s hasSuffix:@"/"] ? s : [s stringByAppendingString:@"/"]; }

@implementation NSProcessInfo
+ (NSProcessInfo *)processInfo { static id p; static dispatch_once_t once; dispatch_once(&once, ^{ p = [[NSProcessInfo alloc] init]; }); return p; }
- (void)dealloc { [_name release]; [super dealloc]; }
- (NSDictionary *)environment {
  NSMutableDictionary *d = [NSMutableDictionary dictionary];
  for (char **e = *_NSGetEnviron(); e && *e; e++) { char *v = strchr(*e, '='); if (!v) continue; NSString *k = AUTO(CFStringCreateWithBytes(DEFAULT, (const UInt8 *)*e, v - *e, kCFStringEncodingUTF8, false)), *s = file(v + 1); if (k && s) [d setObject:s forKey:k]; }
  return d;
}
- (NSArray *)arguments { NSMutableArray *a = [NSMutableArray array]; char **v = *_NSGetArgv(); for (int i = 0; i < *_NSGetArgc() && v[i]; i++) { NSString *s = file(v[i]); [a addObject:s ? s : @""]; } return a; }
- (NSString *)hostName { char b[256] = ""; gethostname(b, sizeof b - 1); return *b ? file(b) : @"localhost"; }
- (NSString *)processName { @synchronized(self) { return _name ? [[_name retain] autorelease] : [[[self arguments] objectAtIndex:0] lastPathComponent]; } }
- (void)setProcessName:(NSString *)n { @synchronized(self) { n = [n copy]; [_name release]; _name = n; } }
- (int)processIdentifier { return getpid(); }
- (NSString *)globallyUniqueString {
  static unsigned long n; CFUUIDRef u = CFUUIDCreate(DEFAULT); NSString *s = AUTO(CFUUIDCreateString(DEFAULT, u)); CFRelease(u);
  return [NSString stringWithFormat:@"%@-%d-%016lX", s, getpid(), __atomic_add_fetch(&n, 1, __ATOMIC_RELAXED)];
}
static long number(const char *name) { long v = 0; size_t n = sizeof v; return sysctlbyname(name, &v, &n, NULL, 0) ? 0 : v; }
static NSString *text(const char *name) { char b[128] = ""; size_t n = sizeof b - 1; return sysctlbyname(name, b, &n, NULL, 0) ? @"" : file(b); }
- (NSOperatingSystemVersion)operatingSystemVersion {
  NSOperatingSystemVersion v = {0, 0, 0}; NSArray *a = [text("kern.osproductversion") componentsSeparatedByString:@"."]; NSUInteger n = [a count];
  if (n > 0) v.majorVersion = [[a objectAtIndex:0] integerValue];
  if (n > 1) v.minorVersion = [[a objectAtIndex:1] integerValue];
  if (n > 2) v.patchVersion = [[a objectAtIndex:2] integerValue];
  return v;
}
- (NSString *)operatingSystemVersionString { return [NSString stringWithFormat:@"Version %@ (Build %@)", text("kern.osproductversion"), text("kern.osversion")]; }
- (BOOL)isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion)w {
  NSOperatingSystemVersion v = [self operatingSystemVersion];
  return v.majorVersion != w.majorVersion ? v.majorVersion > w.majorVersion : v.minorVersion != w.minorVersion ? v.minorVersion > w.minorVersion : v.patchVersion >= w.patchVersion;
}
- (NSUInteger)operatingSystem { return 5; }
- (NSString *)operatingSystemName { return @"NSMACHOperatingSystem"; }
- (NSUInteger)processorCount { return (NSUInteger)MAX((int)number("hw.ncpu"), 1); }
- (NSUInteger)activeProcessorCount { return (NSUInteger)MAX((int)number("hw.activecpu"), 1); }
- (unsigned long long)physicalMemory { return (unsigned long long)number("hw.memsize"); }
- (NSTimeInterval)systemUptime { return (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW) * 1e-9; }
- (NSString *)userName { return NSUserName(); }
- (NSString *)fullUserName { return NSFullUserName(); }
- (NSProcessInfoThermalState)thermalState { return NSProcessInfoThermalStateNominal; }
- (BOOL)isLowPowerModeEnabled { return NO; }
- (BOOL)automaticTerminationSupportEnabled { return NO; }
- (void)setAutomaticTerminationSupportEnabled:(BOOL)b {}
- (void)disableSuddenTermination {}
- (void)enableSuddenTermination {}
- (void)disableAutomaticTermination:(NSString *)why {}
- (void)enableAutomaticTermination:(NSString *)why {}
- (id)beginActivityWithOptions:(NSActivityOptions)o reason:(NSString *)why { CHECK_NIL(why); return [[[NSObject alloc] init] autorelease]; }
- (void)endActivity:(id)a {}
- (void)performActivityWithOptions:(NSActivityOptions)o reason:(NSString *)why usingBlock:(void (^)(void))b { b(); }
@end

// ---- Geometry

const NSPoint NSZeroPoint = {0, 0}; const NSSize NSZeroSize = {0, 0}; const NSRect NSZeroRect = {{0, 0}, {0, 0}}; const NSEdgeInsets NSEdgeInsetsZero = {0, 0, 0, 0};
BOOL NSEqualPoints(NSPoint a, NSPoint b) { return a.x == b.x && a.y == b.y; }
BOOL NSEqualSizes(NSSize a, NSSize b) { return a.width == b.width && a.height == b.height; }
BOOL NSEqualRects(NSRect a, NSRect b) { return NSEqualPoints(a.origin, b.origin) && NSEqualSizes(a.size, b.size); }
BOOL NSEdgeInsetsEqual(NSEdgeInsets a, NSEdgeInsets b) { return a.top == b.top && a.left == b.left && a.bottom == b.bottom && a.right == b.right; }
BOOL NSIsEmptyRect(NSRect r) { return !(r.size.width > 0 && r.size.height > 0); }
BOOL NSMouseInRect(NSPoint p, NSRect r, BOOL flipped) { return p.x >= NSMinX(r) && p.x < NSMaxX(r) && (flipped ? p.y >= NSMinY(r) && p.y < NSMaxY(r) : p.y > NSMinY(r) && p.y <= NSMaxY(r)); }
BOOL NSPointInRect(NSPoint p, NSRect r) { return NSMouseInRect(p, r, YES); }
BOOL NSContainsRect(NSRect a, NSRect b) { return !NSIsEmptyRect(b) && NSMinX(a) <= NSMinX(b) && NSMinY(a) <= NSMinY(b) && NSMaxX(a) >= NSMaxX(b) && NSMaxY(a) >= NSMaxY(b); }
BOOL NSIntersectsRect(NSRect a, NSRect b) { return !NSIsEmptyRect(a) && !NSIsEmptyRect(b) && NSMinX(a) < NSMaxX(b) && NSMinX(b) < NSMaxX(a) && NSMinY(a) < NSMaxY(b) && NSMinY(b) < NSMaxY(a); }
NSRect NSInsetRect(NSRect r, CGFloat x, CGFloat y) { return NSMakeRect(r.origin.x + x, r.origin.y + y, r.size.width - 2 * x, r.size.height - 2 * y); }
NSRect NSOffsetRect(NSRect r, CGFloat x, CGFloat y) { r.origin.x += x; r.origin.y += y; return r; }
NSRect NSIntegralRect(NSRect r) { if (NSIsEmptyRect(r)) return NSZeroRect; CGFloat x = floor(NSMinX(r)), y = floor(NSMinY(r)); return NSMakeRect(x, y, ceil(NSMaxX(r)) - x, ceil(NSMaxY(r)) - y); }
NSRect NSUnionRect(NSRect a, NSRect b) {
  if (NSIsEmptyRect(a)) return NSIsEmptyRect(b) ? NSZeroRect : b;
  if (NSIsEmptyRect(b)) return a;
  CGFloat x = MIN(NSMinX(a), NSMinX(b)), y = MIN(NSMinY(a), NSMinY(b)); return NSMakeRect(x, y, MAX(NSMaxX(a), NSMaxX(b)) - x, MAX(NSMaxY(a), NSMaxY(b)) - y);
}
NSRect NSIntersectionRect(NSRect a, NSRect b) { if (!NSIntersectsRect(a, b)) return NSZeroRect; CGFloat x = MAX(NSMinX(a), NSMinX(b)), y = MAX(NSMinY(a), NSMinY(b)); return NSMakeRect(x, y, MIN(NSMaxX(a), NSMaxX(b)) - x, MIN(NSMaxY(a), NSMaxY(b)) - y); }
void NSDivideRect(NSRect r, NSRect *slice, NSRect *rest, CGFloat n, NSRectEdge edge) {
  NSRect a = r, b = r; n = MAX(n, 0);
  if (edge == NSRectEdgeMinX || edge == NSRectEdgeMaxX) { n = MIN(n, r.size.width); a.size.width = n; b.size.width -= n; if (edge == NSRectEdgeMinX) b.origin.x += n; else a.origin.x += b.size.width; }
  else { n = MIN(n, r.size.height); a.size.height = n; b.size.height -= n; if (edge == NSRectEdgeMinY) b.origin.y += n; else a.origin.y += b.size.height; }
  if (slice) *slice = a;
  if (rest) *rest = b;
}
NSString *NSStringFromPoint(NSPoint p) { return [NSString stringWithFormat:@"{%.17g, %.17g}", p.x, p.y]; }
NSString *NSStringFromSize(NSSize s) { return [NSString stringWithFormat:@"{%.17g, %.17g}", s.width, s.height]; }
NSString *NSStringFromRect(NSRect r) { return [NSString stringWithFormat:@"{%@, %@}", NSStringFromPoint(r.origin), NSStringFromSize(r.size)]; }
static void numbers(NSString *s, double *v, int n) {
  const char *p = [s UTF8String];
  for (int i = 0; p && *p && i < n; i++) { while (*p && !strchr("+-.0123456789", *p)) p++; char *e; v[i] = strtod(p, &e); p = e > p ? e : p + (*p != 0); }
}
NSPoint NSPointFromString(NSString *s) { double v[2] = {0}; numbers(s, v, 2); return NSMakePoint(v[0], v[1]); }
NSSize NSSizeFromString(NSString *s) { double v[2] = {0}; numbers(s, v, 2); return NSMakeSize(v[0], v[1]); }
NSRect NSRectFromString(NSString *s) { double v[4] = {0}; numbers(s, v, 4); return NSMakeRect(v[0], v[1], v[2], v[3]); }
@implementation NSValue (NSValueGeometryExtensions)
#define GEOMETRY(Make, get, Type) + (NSValue *)valueWith##Make:(Type)v { return [self valueWithBytes:&v objCType:@encode(Type)]; } - (Type)get { Type v; memset(&v, 0, sizeof v); [self getValue:&v size:sizeof v]; return v; }
GEOMETRY(Point, pointValue, NSPoint) GEOMETRY(Size, sizeValue, NSSize) GEOMETRY(Rect, rectValue, NSRect) GEOMETRY(EdgeInsets, edgeInsetsValue, NSEdgeInsets)
@end

@implementation NSUUID { CFUUIDBytes _b; }
+ (id)UUID { return [[[self alloc] init] autorelease]; }
- (id)_take:(CFUUIDRef)u { if (!u) { [self release]; return nil; } _b = CFUUIDGetUUIDBytes(u); CFRelease(u); return self; }
- (id)init { return (self = [super init]) ? [self _take:CFUUIDCreate(NULL)] : nil; }
- (id)initWithUUIDBytes:(const unsigned char *)b { if ((self = [super init])) memcpy(&_b, b, 16); return self; }
// CoreFoundation reads any text; only the full form is one here.
- (id)initWithUUIDString:(NSString *)s {
  BOOL good = [s length] == 36; for (NSUInteger i = 0; good && i < 36; i++) { unichar c = [s characterAtIndex:i]; good = i == 8 || i == 13 || i == 18 || i == 23 ? c == '-' : c < 128 && isxdigit(c); }
  if (!(self = [super init])) return nil; return [self _take:good ? CFUUIDCreateFromString(NULL, (CFStringRef)s) : NULL];
}
- (void)getUUIDBytes:(unsigned char *)b { memcpy(b, &_b, 16); }
- (NSString *)UUIDString { CFUUIDRef u = CFUUIDCreateFromUUIDBytes(NULL, _b); NSString *s = (NSString *)CFUUIDCreateString(NULL, u); CFRelease(u); return [s autorelease]; } - (NSString *)description { return [self UUIDString]; }
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[NSUUID class]] && !memcmp(&_b, &((NSUUID *)o)->_b, 16); } - (NSUInteger)hash { NSUInteger h; memcpy(&h, &_b, sizeof h); return h; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; } + (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeBytes:(const uint8_t *)&_b length:16 forKey:@"NS.uuidbytes"]; }
- (id)initWithCoder:(NSCoder *)c { NSUInteger n = 0; const uint8_t *b = [c decodeBytesForKey:@"NS.uuidbytes" returnedLength:&n]; if (n != 16) { [self release]; return nil; } return [self initWithUUIDBytes:b]; }
@end
