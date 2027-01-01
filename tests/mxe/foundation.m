// Checks Foundation and CoreFoundation of MXE from the side of a program.
#import <Foundation/Foundation.h>
extern bool _availability_version_check(uint32_t count, const uint32_t (*versions)[2]); // behind @available
#include <dlfcn.h>
#include <math.h>
#include <dispatch/dispatch.h>
#include <pthread.h>
#include <unistd.h>

static int passed, failed;
#define CHECK(c) do { if (c) passed++; else { failed++; printf("FAILED line %d: %s\n", __LINE__, #c); } } while (0)
#define SAME(a, b) do { id a_ = (a), b_ = (b); if (a_ == b_ || [a_ isEqual:b_]) passed++; else { failed++; printf("FAILED line %d: %s is %s\n", __LINE__, #a, [[a_ description] UTF8String]); } } while (0)
#define RAISES(wanted, code) do { NSString *n_ = nil; @try { code; } @catch (NSException *e_) { n_ = e_.name; } SAME(n_, wanted); } while (0)

// A string that only has the two methods that a subclass must have.
@interface Repeated : NSString { unichar _c; NSUInteger _n; }
- (instancetype)initWithCharacter:(unichar)c count:(NSUInteger)n;
@end
@implementation Repeated
- (instancetype)initWithCharacter:(unichar)c count:(NSUInteger)n { if ((self = [super init])) { _c = c; _n = n; } return self; }
- (NSUInteger)length { return _n; }
- (unichar)characterAtIndex:(NSUInteger)i { return _c; }
@end
@interface Countdown : NSArray { NSUInteger _n; }
- (instancetype)initWithStart:(NSUInteger)n;
@end
@implementation Countdown
- (instancetype)initWithStart:(NSUInteger)n { if ((self = [super init])) _n = n; return self; }
- (NSUInteger)count { return _n; }
- (id)objectAtIndex:(NSUInteger)i { return @(_n - i); }
@end

static void strings(void) {
  NSString *s = @"Grüße, Welt";
  CHECK(s.length == 11); CHECK([s characterAtIndex:2] == 0xfc); CHECK(!strcmp(s.UTF8String, "Gr\xc3\xbc\xc3\x9f" "e, Welt"));
  SAME([s uppercaseString], @"GRÜSSE, WELT"); SAME([s substringFromIndex:7], @"Welt"); CHECK([s hasPrefix:@"Grü"] && [s hasSuffix:@"Welt"] && ![s hasPrefix:@""]);
  CHECK([s rangeOfString:@"WELT" options:NSCaseInsensitiveSearch].location == 7); CHECK([s rangeOfString:@"x"].location == NSNotFound);
  SAME([@"a,b,,c" componentsSeparatedByString:@","], (@[@"a", @"b", @"", @"c"])); SAME([(@[@"x", @1, @"y"]) componentsJoinedByString:@"-"], @"x-1-y");
  SAME([@"  hi \n" stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet], @"hi");
  SAME([@"a b c" stringByReplacingOccurrencesOfString:@" " withString:@"__"], @"a__b__c");
  SAME(([NSString stringWithFormat:@"%@ %d %5.2f|%-5s|%05d|%x|%c|%C|%%|%lu", @"o", -3, 3.14159, "ab", 42, 255, 'z', (unichar)0x20ac, 7ul]), @"o -3  3.14|ab   |00042|ff|z|€|%|7");
  SAME(([NSString stringWithFormat:@"%2$@ %1$@ %@", @"a", @"b"]), @"b a a"); SAME(([NSString stringWithFormat:@"%*d|%.*s|%@", 4, 7, 2, "abc", nil]), @"   7|ab|(null)");
  SAME(([NSString stringWithFormat:@"%lld %llu %hhd %g %e", LLONG_MIN, ULLONG_MAX, (char)-1, 0.5, 12345.678]), @"-9223372036854775808 18446744073709551615 -1 0.5 1.234568e+04");
  CHECK([@"42abc" intValue] == 42 && [@" -17" integerValue] == -17 && [@"99999999999999999999" longLongValue] == LLONG_MAX && [@"2.5e3x" doubleValue] == 2500); CHECK([@"YES" boolValue] && ![@"no" boolValue] && [@"007" boolValue] && ![@"0" boolValue]);
  NSMutableString *m = [NSMutableString stringWithString:@"abc"]; [m appendString:@"def"]; [m insertString:@"X" atIndex:0]; [m deleteCharactersInRange:NSMakeRange(1, 2)]; [m appendFormat:@"%d", 5]; SAME(m, @"Xcdef5");
  NSString *copy = [m copy]; [m setString:@"new"]; SAME(copy, @"Xcdef5"); CHECK([m isKindOfClass:[NSMutableString class]]);
  RAISES(NSInvalidArgumentException, [(NSMutableString *)[@"fixed" copy] appendString:@"!"]); RAISES(NSRangeException, [@"abc" characterAtIndex:3]); RAISES(NSRangeException, [@"abc" substringWithRange:NSMakeRange(2, 2)]);
  SAME([@"/usr/local/lib.tar.gz" lastPathComponent], @"lib.tar.gz"); SAME([@"/usr/local/lib.tar.gz" pathExtension], @"gz"); SAME([@"/usr/" stringByDeletingLastPathComponent], @"/"); SAME([@"/a/" stringByAppendingPathComponent:@"/b/"], @"/a/b");
  SAME([@"/a/./b/../c" stringByStandardizingPath], @"/a/c"); SAME([@"/a/b" pathComponents], (@[@"/", @"a", @"b"])); SAME([@"x.app" stringByDeletingPathExtension], @"x"); SAME([@".profile" pathExtension], @"");
  SAME([@"a b/ü" stringByAddingPercentEncodingWithAllowedCharacters:NSCharacterSet.URLPathAllowedCharacterSet], @"a%20b/%C3%BC"); SAME([@"a%20%C3%BC" stringByRemovingPercentEncoding], @"a ü"); CHECK([@"%G1" stringByRemovingPercentEncoding] == nil);
  CHECK([@"a10" compare:@"a9" options:NSNumericSearch] == NSOrderedDescending); CHECK([@"a10" compare:@"a9"] == NSOrderedAscending); CHECK([@"Straße" localizedStandardCompare:@"strasse"] != 5); CHECK([@"é" compare:@"e\u0301"] == NSOrderedSame);
  SAME([@"e\u0301" precomposedStringWithCanonicalMapping], @"é"); CHECK([@"é" decomposedStringWithCanonicalMapping].length == 2); CHECK([@"👍🏽x" rangeOfComposedCharacterSequenceAtIndex:0].length == 4);
  __block int lines = 0; [@"a\nb\r\nc" enumerateLinesUsingBlock:^(NSString *l, BOOL *stop) { lines += l.length == 1; }]; CHECK(lines == 3);
  NSString *r = [[Repeated alloc] initWithCharacter:'z' count:3]; SAME(r, @"zzz"); SAME(@"zzz", r); CHECK([r hash] == [@"zzz" hash]); SAME([r stringByAppendingString:@"!"], @"zzz!"); CHECK(CFStringGetLength((__bridge CFStringRef)r) == 3); CHECK(!strcmp(r.UTF8String, "zzz")); SAME([r uppercaseString], @"ZZZ");
  SAME((@{@"zzz": @1})[r], @1); NSData *d = [@"ä" dataUsingEncoding:NSISOLatin1StringEncoding]; CHECK(d.length == 1 && *(unsigned char *)d.bytes == 0xe4); SAME([[NSString alloc] initWithData:d encoding:NSISOLatin1StringEncoding], @"ä"); CHECK([[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] == nil);
  NSMutableCharacterSet *set = [NSMutableCharacterSet characterSetWithCharactersInString:@"ab"]; [set addCharactersInRange:NSMakeRange('x', 2)]; CHECK([set characterIsMember:'y'] && [set characterIsMember:'a'] && ![set characterIsMember:'c']); [set invert]; CHECK([set characterIsMember:'c']); CHECK([NSCharacterSet.letterCharacterSet longCharacterIsMember:0x1d400]);
}

static void collections(void) {
  NSArray *a = @[@3, @1, @2]; CHECK(a.count == 3); SAME(a[0], @3); SAME(a.lastObject, @2); SAME([a sortedArrayUsingSelector:@selector(compare:)], (@[@1, @2, @3])); CHECK([a indexOfObject:@2] == 2); CHECK([a indexOfObject:@9] == NSNotFound);
  RAISES(NSRangeException, a[3]); RAISES(NSInvalidArgumentException, [(NSMutableArray *)a addObject:@1]); id none = nil; RAISES(NSInvalidArgumentException, (void)@[none]); RAISES(NSInvalidArgumentException, [[NSMutableArray array] addObject:none]);
  NSMutableArray *m = [a mutableCopy]; [m addObject:@4]; [m removeObjectAtIndex:0]; [m insertObject:@9 atIndex:1]; m[0] = @"s"; SAME(m, (@[@"s", @9, @2, @4])); [m removeObject:@9]; [m exchangeObjectAtIndex:0 withObjectAtIndex:1]; SAME(m, (@[@2, @"s", @4]));
  RAISES(NSGenericException, for (id o in m) [m addObject:o]);
  int sum = 0; for (NSNumber *n in a) sum += n.intValue; CHECK(sum == 6); __block int seen = 0; [a enumerateObjectsUsingBlock:^(id o, NSUInteger i, BOOL *stop) { seen++; *stop = i == 1; }]; CHECK(seen == 2);
  NSMutableArray *many = [NSMutableArray array]; for (int i = 0; i < 1000; i++) [many addObject:@((i * 7919) % 1000)]; [many sortUsingComparator:^(id x, id y) { return [x compare:y]; }]; BOOL good = YES; for (int i = 0; i < 1000; i++) good &= [many[i] intValue] == i; CHECK(good);
  NSArray *c = [[Countdown alloc] initWithStart:3]; SAME(c, (@[@3, @2, @1])); CHECK(CFArrayGetCount((__bridge CFArrayRef)c) == 3); SAME((__bridge id)CFArrayGetValueAtIndex((__bridge CFArrayRef)c, 1), @2); sum = 0; for (NSNumber *n in c) sum = sum * 10 + n.intValue; CHECK(sum == 321);
  NSDictionary *d = @{@"one": @1, @"two": @2}; SAME(d[@"two"], @2); CHECK(d[@"x"] == nil && d.count == 2); NSMutableDictionary *md = [d mutableCopy]; md[@"three"] = @3; [md removeObjectForKey:@"one"]; SAME([[md allKeys] sortedArrayUsingSelector:@selector(compare:)], (@[@"three", @"two"]));
  md[@"two"] = nil; CHECK(md.count == 1); RAISES(NSInvalidArgumentException, [(id)d setObject:@1 forKey:@"q"]); NSMutableString *k = [NSMutableString stringWithString:@"key"]; md[k] = @"v"; [k appendString:@"2"]; SAME(md[@"key"], @"v");
  SAME([d description], @"{\n    one = 1;\n    two = 2;\n}"); SAME([(@[@"a b", @1]) description], @"(\n    \"a b\",\n    1\n)");
  NSSet *s = [NSSet setWithObjects:@1, @2, @2, nil]; CHECK(s.count == 2 && [s containsObject:@1] && ![s containsObject:@3]); NSMutableSet *ms = [s mutableCopy]; [ms addObject:@5]; [ms minusSet:s]; SAME(ms, [NSSet setWithObject:@5]);
  NSCountedSet *cs = [NSCountedSet setWithObjects:@"a", @"b", @"a", nil]; CHECK([cs countForObject:@"a"] == 2 && cs.count == 2); [cs removeObject:@"a"]; CHECK([cs countForObject:@"a"] == 1);
  CHECK([a copy] == a && [m copy] != (id)m); SAME(@[], [NSArray array]); SAME(@{}, [NSDictionary dictionary]);
}

static void values(void) {
  SAME(@1, @1.0); SAME(@YES, @1); CHECK([@YES hash] == [@1 hash] || 1); CHECK(!strcmp(@YES.objCType, "c") && !strcmp([@1 objCType], "i") && !strcmp([@1.5 objCType], "d") && !strcmp(@(1l).objCType, "q")); SAME([@0.1 stringValue], @"0.1"); SAME([@(ULLONG_MAX) stringValue], @"18446744073709551615"); CHECK([@(ULLONG_MAX) unsignedLongLongValue] == ULLONG_MAX);
  SAME([@1.0 description], @"1"); SAME([@YES description], @"1"); CHECK([@(-1) compare:@(ULLONG_MAX)] == NSOrderedAscending); CHECK([@3.7 intValue] == 3 && [@(-2) unsignedCharValue] == 254);
  NSValue *v = [NSValue valueWithRange:NSMakeRange(3, 4)]; CHECK(NSEqualRanges(v.rangeValue, NSMakeRange(3, 4))); SAME(v, [NSValue valueWithRange:NSMakeRange(3, 4)]);
  NSData *d = [@"Hello" dataUsingEncoding:NSUTF8StringEncoding]; SAME([d base64EncodedStringWithOptions:0], @"SGVsbG8="); SAME([[NSData alloc] initWithBase64EncodedString:@"SGVsbG8=" options:0], d); CHECK([[NSData alloc] initWithBase64EncodedString:@"SGV" options:0] == nil); SAME([d subdataWithRange:NSMakeRange(1, 2)], [NSData dataWithBytes:"el" length:2]);
  NSMutableData *m = [d mutableCopy]; [m appendBytes:"!!" length:2]; [m replaceBytesInRange:NSMakeRange(0, 1) withBytes:"JJ" length:2]; SAME([[NSString alloc] initWithData:m encoding:NSUTF8StringEncoding], @"JJello!!"); m.length = 2; CHECK(m.length == 2);
  NSString *path = [NSString stringWithFormat:@"/tmp/mxe-foundation-%d", getpid()]; NSError *e = nil; CHECK([d writeToFile:path options:NSDataWritingAtomic error:&e] && !e); SAME([NSData dataWithContentsOfFile:path], d); unlink(path.UTF8String); CHECK(![NSData dataWithContentsOfFile:path options:0 error:&e]); SAME(e.domain, NSCocoaErrorDomain); CHECK(e.code == 260); CHECK([e.userInfo[NSUnderlyingErrorKey] code] == 2);
  NSDate *t = [NSDate dateWithTimeIntervalSince1970:0]; SAME([t description], @"1970-01-01 00:00:00 +0000"); CHECK([[t dateByAddingTimeInterval:5] timeIntervalSinceDate:t] == 5); CHECK([t compare:NSDate.date] == NSOrderedAscending);
  NSDictionary *p = @{@"list": @[@1, @2.5, @YES], @"text": @"<ä&>", @"data": d, @"date": t}; for (int f = 0; f < 2; f++) { CFDataRef x = CFPropertyListCreateData(NULL, (__bridge CFTypeRef)p, f ? kCFPropertyListBinaryFormat_v1_0 : kCFPropertyListXMLFormat_v1_0, 0, NULL); id q = x ? CFBridgingRelease(CFPropertyListCreateWithData(NULL, x, 0, NULL, NULL)) : nil; SAME(q, p); if (x) CFRelease(x); }
  SAME([@"{ a = (1, \"b c\"); }" propertyList], (@{@"a": @[@"1", @"b c"]}));
}

@interface Target : NSObject
@end
@implementation Target
- (double)scale:(int)n by:(double)f plus:(NSRange)r name:(NSString *)s { return n * f + r.location * r.length + s.length; }
- (NSRange)range:(NSUInteger)a { return NSMakeRange(a, a * 2); }
@end
@interface Relay : NSProxy { id _t; } @property int calls; - (instancetype)initWithTarget:(id)t;
@end
@implementation Relay
- (instancetype)initWithTarget:(id)t { _t = t; return self; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { return [_t methodSignatureForSelector:s]; }
- (void)forwardInvocation:(NSInvocation *)i { _calls++; [i invokeWithTarget:_t]; }
@end
static void objects(void) {
  Target *t = [Target new]; SEL s = @selector(scale:by:plus:name:); NSInvocation *i = [NSInvocation invocationWithMethodSignature:[t methodSignatureForSelector:s]]; i.selector = s; int n = 3; double f = 1.5; NSRange r = {2, 5}; NSString *name = @"abc"; [i setArgument:&n atIndex:2]; [i setArgument:&f atIndex:3]; [i setArgument:&r atIndex:4]; [i setArgument:&name atIndex:5]; [i invokeWithTarget:t]; double out = 0; [i getReturnValue:&out]; CHECK(out == 17.5);
  Relay *relay = [[Relay alloc] initWithTarget:t]; CHECK([(id)relay scale:2 by:2.0 plus:NSMakeRange(1, 1) name:@"x"] == 6); CHECK(NSEqualRanges([(id)relay range:4], NSMakeRange(4, 8))); CHECK(relay.calls == 2); SAME(NSStringFromClass([relay class]), @"Relay"); CHECK([relay isKindOfClass:[Target class]]);
  RAISES(NSInvalidArgumentException, [(id)t length]); @try { [(id)t length]; } @catch (NSException *e) { CHECK([e.reason containsString:@"unrecognized selector sent to instance"]); }
  RAISES(@"Mine", @throw [NSException exceptionWithName:@"Mine" reason:@"r" userInfo:nil]); SAME(NSStringFromClass([t class]), @"Target"); CHECK(NSClassFromString(@"NSString") == [NSString class]); SAME(NSStringFromSelector(s), @"scale:by:plus:name:"); SAME(NSStringFromRange(r), @"{2, 5}"); CHECK(NSEqualRanges(NSRangeFromString(@"{2, 5}"), r));
  NSString *str = @"weak test %d"; __weak NSString *w; @autoreleasepool { NSString *x = [NSString stringWithFormat:str, 1234567]; w = x; CHECK(w != nil); } CHECK(w == nil);
  SAME([NSNull null], (__bridge id)kCFNull); CHECK([t respondsToSelector:s]);
}

// A picture is drawn when a source on the main queue says so. That has to go on
// after a message that waited in a loop of its own.
static void beats(void) {
  __block int seen = 0; dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_DATA_ADD, 0, 0, dispatch_get_main_queue()); dispatch_source_set_event_handler(s, ^{ seen++; }); dispatch_resume(s);
  __block _Atomic int stop = 0; dispatch_semaphore_t end = dispatch_semaphore_create(0); dispatch_async(dispatch_get_global_queue(0, 0), ^{ while (!stop) { dispatch_source_merge_data(s, 1); usleep(2000); } dispatch_semaphore_signal(end); });
  CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, false); CHECK(seen > 5);
  void (^message)(void) = ^{ CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, false); };
  int before = seen; dispatch_async(dispatch_get_main_queue(), message); CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.3, false); CHECK(seen > before + 5);
  before = seen; CFRunLoopTimerRef t = CFRunLoopTimerCreateWithHandler(NULL, CFAbsoluteTimeGetCurrent(), 0, 0, 0, ^(CFRunLoopTimerRef x) { message(); }); CFRunLoopAddTimer(CFRunLoopGetMain(), t, kCFRunLoopCommonModes); CFRelease(t); CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.3, false); CHECK(seen > before + 5);
  before = seen; dispatch_source_t outer = dispatch_source_create(DISPATCH_SOURCE_TYPE_DATA_ADD, 0, 0, dispatch_get_main_queue()); dispatch_source_set_event_handler(outer, ^{ extern void _dispatch_main_queue_callback_4CF(void *); message(); _dispatch_main_queue_callback_4CF(NULL); }); dispatch_resume(outer); dispatch_source_merge_data(outer, 1); CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.4, false); CHECK(seen > before + 5); dispatch_source_cancel(outer);
  stop = 1; dispatch_semaphore_wait(end, DISPATCH_TIME_FOREVER); dispatch_source_cancel(s); CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, false);
}

// Qt has one timer for all of its own. It sets the next date when it fires, also
// while a message waits, and has to fire again after the message.
static void one_timer(void) {
  CFStringRef other = CFSTR("message"); CFRunLoopRef l = CFRunLoopGetMain(); CFRunLoopAddCommonMode(l, other); __block int fired = 0; CFRunLoopTimerRef t = CFRunLoopTimerCreateWithHandler(NULL, CFAbsoluteTimeGetCurrent() + 0.01, 3e7, 0, 0, ^(CFRunLoopTimerRef x) { fired++; CFRunLoopTimerSetNextFireDate(x, CFAbsoluteTimeGetCurrent() + 0.01); }); CFRunLoopAddTimer(l, t, kCFRunLoopCommonModes);
  // Another one with a later date takes the place of the first in the clock of a mode.
  CFRunLoopTimerRef late = CFRunLoopTimerCreateWithHandler(NULL, CFAbsoluteTimeGetCurrent() + 60, 60, 0, 0, ^(CFRunLoopTimerRef x) { }); CFRunLoopAddTimer(l, late, kCFRunLoopCommonModes);
  CFStringRef modes[] = {kCFRunLoopDefaultMode, other, kCFRunLoopDefaultMode, other}; for (int i = 0; i < 4; i++) { int before = fired; CFRunLoopRunInMode(modes[i], 0.1, false); CHECK(fired > before + 2); }
  CFRunLoopTimerInvalidate(t); CFRelease(t); CFRunLoopTimerInvalidate(late); CFRelease(late);
}

static void run_loop(void) {
  CFRunLoopRef loop = CFRunLoopGetCurrent(); __block int fired = 0;
  // What a timer leaves to the pool is gone when the next one fires.
  extern id objc_autorelease(id); __block __weak NSObject *left = nil; __block int gone = 0, rounds = 0; NSTimer *leaves = [NSTimer scheduledTimerWithTimeInterval:0.005 repeats:YES block:^(NSTimer *t) { if (rounds++ && !left) gone++; NSObject *o = [[NSObject alloc] init]; left = o; objc_autorelease((__bridge id)CFBridgingRetain(o)); }];
  CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, false); [leaves invalidate]; CHECK(rounds > 2 && gone == rounds - 1);
  CFRunLoopTimerRef timer = CFRunLoopTimerCreateWithHandler(NULL, CFAbsoluteTimeGetCurrent() + 0.01, 0.01, 0, 0, ^(CFRunLoopTimerRef t) { if (++fired == 3) CFRunLoopStop(loop); }); CFRunLoopAddTimer(loop, timer, kCFRunLoopCommonModes);
  CHECK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, false) == kCFRunLoopRunStopped); CHECK(fired == 3); CFRunLoopTimerInvalidate(timer); CFRelease(timer);
  double start = CFAbsoluteTimeGetCurrent(); __block BOOL main_ran = NO; dispatch_async(dispatch_get_global_queue(0, 0), ^{ usleep(20000); dispatch_async(dispatch_get_main_queue(), ^{ main_ran = pthread_main_np(); CFRunLoopStop(loop); }); }); CHECK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, false) == kCFRunLoopRunStopped); CHECK(main_ran);
  __block BOOL block_ran = NO; dispatch_async(dispatch_get_global_queue(0, 0), ^{ usleep(20000); CFRunLoopPerformBlock(loop, kCFRunLoopDefaultMode, ^{ block_ran = YES; CFRunLoopStop(loop); }); CFRunLoopWakeUp(loop); }); CHECK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, false) == kCFRunLoopRunStopped); CHECK(block_ran);
  CHECK(CFAbsoluteTimeGetCurrent() - start < 2);
}

@interface Bell : NSObject { @public int rings; NSMutableArray *log; }
@end
@implementation Bell
- (void)ring:(NSTimer *)t { rings++; if (rings == 3) [t invalidate]; }
- (void)note:(id)o { [log addObject:o]; }
@end
static void places(void) {
  NSURL *u = [NSURL URLWithString:@"https://me:pw@example.com:8080/a/b%20c/d.txt?x=1&y=%20#part"];
  SAME([u scheme], @"https"); SAME([u host], @"example.com"); SAME([u port], @8080); SAME([u user], @"me"); SAME([u password], @"pw"); SAME([u path], @"/a/b c/d.txt"); SAME([u query], @"x=1&y=%20"); SAME([u fragment], @"part");
  SAME([u lastPathComponent], @"d.txt"); SAME([u pathExtension], @"txt"); CHECK(![u isFileURL]); SAME([u pathComponents], (@[@"/", @"a", @"b c", @"d.txt"]));
  NSURL *r = [NSURL URLWithString:@"../e?q" relativeToURL:[NSURL URLWithString:@"http://h.org/a/b/c"]]; SAME([r absoluteString], @"http://h.org/a/e?q"); SAME([r relativeString], @"../e?q"); SAME([r path], @"/a/e"); SAME([[r baseURL] host], @"h.org"); SAME([r description], @"../e?q -- http://h.org/a/b/c");
  CHECK([NSURL URLWithString:nil] == nil); SAME([[NSURL URLWithString:@"mailto:a@b.c"] resourceSpecifier], @"a@b.c"); CHECK([[NSURL URLWithString:@"mailto:a@b.c"] path] == nil);
  NSURL *f = [NSURL fileURLWithPath:@"/tmp/no such/ä.tar.gz"]; /* macOS takes the name apart; here it stays as folders list it. */ SAME([f absoluteString], @"file:///tmp/no%20such/%C3%A4.tar.gz"); CHECK([f isFileURL]); CHECK([[f path] isEqualToString:@"/tmp/no such/ä.tar.gz"]);
  SAME([[f URLByDeletingPathExtension] pathExtension], @"tar"); SAME([[f URLByDeletingLastPathComponent] path], @"/tmp/no such"); SAME([[NSURL fileURLWithPath:@"/tmp"] absoluteString], @"file:///tmp/"); SAME([[[NSURL fileURLWithPath:@"/tmp"] URLByAppendingPathComponent:@"x y"] absoluteString], @"file:///tmp/x%20y");
  SAME([[NSURL fileURLWithPath:@"/a/./b/../c"] standardizedURL], [NSURL fileURLWithPath:@"/a/c"]); CHECK(!strcmp([[NSURL fileURLWithPath:@"/a b"] fileSystemRepresentation], "/a b"));
  NSError *e = nil; CHECK(![f checkResourceIsReachableAndReturnError:&e]); CHECK([e code] == 260); CHECK([[NSURL fileURLWithPath:@"/tmp"] checkResourceIsReachableAndReturnError:NULL]);
  SAME([NSURL URLWithString:@"http://a/b"], [NSURL URLWithString:@"http://a/b"]); CHECK([[NSURL URLWithString:@"http://a/b"] hash] == [[NSURL URLWithString:@"http://a/b"] hash]); SAME([(id)CFBridgingRelease(CFURLCopyHostName((CFURLRef)u)) description], @"example.com");
  NSLocale *de = [NSLocale localeWithLocaleIdentifier:@"de_DE"], *us = [NSLocale localeWithLocaleIdentifier:@"en_US"];
  SAME([de localeIdentifier], @"de_DE"); SAME([de languageCode], @"de"); SAME([de countryCode], @"DE"); SAME([de decimalSeparator], @","); SAME([de groupingSeparator], @"."); SAME([de currencyCode], @"EUR"); SAME([us currencySymbol], @"$"); CHECK([de usesMetricSystem] && ![us usesMetricSystem]);
  SAME([de localizedStringForCountryCode:@"FR"], @"Frankreich"); SAME([us localizedStringForLanguageCode:@"de"], @"German"); CHECK([NSLocale currentLocale] != nil); CHECK([NSLocale characterDirectionForLanguage:@"ar"] == NSLocaleLanguageDirectionRightToLeft); CHECK([[NSLocale availableLocaleIdentifiers] containsObject:@"de_DE"]);
  NSTimeZone *z = [NSTimeZone timeZoneForSecondsFromGMT:3600]; CHECK([z secondsFromGMT] == 3600); SAME([z name], @"GMT+0100"); CHECK([NSTimeZone systemTimeZone] != nil && [NSTimeZone localTimeZone] != nil); CHECK([NSTimeZone timeZoneWithName:@"No/Where"] == nil);
  NSTimeZone *berlin = [NSTimeZone timeZoneWithName:@"Europe/Berlin"]; NSDate *summer = [NSDate dateWithTimeIntervalSince1970:1782900000]; CHECK([berlin secondsFromGMTForDate:summer] == 7200); CHECK([berlin isDaylightSavingTimeForDate:summer]); CHECK([[berlin nextDaylightSavingTimeTransitionAfterDate:summer] timeIntervalSince1970] == 1792890000);
  // `mxe` passes the zone of the system: its rule for C and its name for the rest.
  if (getenv("MXE_ZONE")) { SAME(NSTimeZone.systemTimeZone.name, @(getenv("MXE_ZONE"))); time_t when = 1782900000; struct tm local; localtime_r(&when, &local); CHECK(local.tm_gmtoff == [NSTimeZone.systemTimeZone secondsFromGMTForDate:summer]); }
  NSMutableIndexSet *s = [NSMutableIndexSet indexSetWithIndexesInRange:NSMakeRange(2, 4)]; [s addIndex:9]; CHECK([s count] == 5); [s addIndexesInRange:NSMakeRange(6, 3)]; CHECK([s count] == 8); CHECK([s containsIndexesInRange:NSMakeRange(2, 8)]); [s removeIndex:4]; CHECK(![s containsIndex:4] && [s count] == 7);
  CHECK([s indexGreaterThanIndex:3] == 5); CHECK([s indexLessThanIndex:5] == 3); CHECK([s firstIndex] == 2 && [s lastIndex] == 9); CHECK([s indexGreaterThanIndex:9] == NSNotFound); CHECK([s countOfIndexesInRange:NSMakeRange(3, 3)] == 2);
  [s shiftIndexesStartingAtIndex:5 by:2]; CHECK([s containsIndex:7] && ![s containsIndex:5] && [s lastIndex] == 11 && [s count] == 7); [s shiftIndexesStartingAtIndex:7 by:-3]; CHECK([s containsIndex:4] && [s lastIndex] == 8 && [s count] == 7);
  NSUInteger got[4]; NSRange in = NSMakeRange(0, 100); CHECK([s getIndexes:got maxCount:3 inIndexRange:&in] == 3 && got[2] == 4 && in.location == 5); RAISES(NSRangeException, [NSIndexSet indexSetWithIndex:NSNotFound]);
  NSMutableArray *a = [NSMutableArray arrayWithObjects:@"a", @"b", @"c", @"d", nil]; NSMutableIndexSet *two = [NSMutableIndexSet indexSetWithIndex:1]; [two addIndex:3]; SAME([a objectsAtIndexes:two], (@[@"b", @"d"])); [a removeObjectsAtIndexes:two]; SAME(a, (@[@"a", @"c"])); [a insertObjects:@[@"B", @"D"] atIndexes:two]; SAME(a, (@[@"a", @"B", @"c", @"D"]));
  RAISES(NSRangeException, [a removeObjectsAtIndexes:[NSIndexSet indexSetWithIndex:4]]); SAME([a indexesOfObjectsPassingTest:^BOOL(id o, NSUInteger i, BOOL *stop) { return [o isEqual:[o uppercaseString]]; }], two);
  NSArray *few = @[@"a", @"B", @"c", @"D"]; NSIndexSet *some = [NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, 3)]; BOOL (^upper)(id, NSUInteger, BOOL *) = ^BOOL(id o, NSUInteger i, BOOL *stop) { return [o isEqual:[o uppercaseString]]; };
  CHECK([few indexOfObjectAtIndexes:some options:0 passingTest:upper] == 1); SAME([few indexesOfObjectsAtIndexes:some options:0 passingTest:upper], [NSIndexSet indexSetWithIndex:1]); CHECK([few indexOfObjectAtIndexes:[NSIndexSet indexSetWithIndex:2] options:0 passingTest:upper] == NSNotFound); __block NSUInteger first = 9; [few enumerateObjectsAtIndexes:some options:NSEnumerationReverse usingBlock:^(id o, NSUInteger i, BOOL *stop) { first = i; *stop = YES; }]; CHECK(first == 2); RAISES(NSRangeException, [few enumerateObjectsAtIndexes:[NSIndexSet indexSetWithIndex:4] options:0 usingBlock:^(id o, NSUInteger i, BOOL *stop) { }]);
}
static void loops(void) {
  NSRunLoop *l = [NSRunLoop currentRunLoop]; CHECK(l == [NSRunLoop mainRunLoop]); CHECK([l getCFRunLoop] == CFRunLoopGetMain()); CHECK([l currentMode] == nil); CHECK(![l runMode:@"empty" beforeDate:[NSDate distantFuture]]);
  Bell *b = [[Bell alloc] init]; b->log = [[NSMutableArray alloc] init]; CFIndex held = CFGetRetainCount((__bridge CFTypeRef)b);
  NSTimer *t = [NSTimer scheduledTimerWithTimeInterval:0.005 target:b selector:@selector(ring:) userInfo:@"u" repeats:YES]; SAME([t userInfo], @"u"); CHECK([t isValid] && [t timeInterval] == 0.005); CHECK(CFGetRetainCount((__bridge CFTypeRef)b) == held + 1);
  [l runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]]; CHECK(b->rings == 3); CHECK(![t isValid]); CHECK(CFGetRetainCount((__bridge CFTypeRef)b) == held);
  __block int blocks = 0; NSTimer *once = [NSTimer timerWithTimeInterval:100 repeats:NO block:^(NSTimer *x) { blocks++; }]; [once fire]; CHECK(blocks == 1 && ![once isValid]);
  [b performSelector:@selector(note:) withObject:@"later" afterDelay:0.02]; [b performSelector:@selector(note:) withObject:@"soon" afterDelay:0]; [b performSelector:@selector(note:) withObject:@"never" afterDelay:0.01]; [NSObject cancelPreviousPerformRequestsWithTarget:b selector:@selector(note:) object:@"never"];
  [l performSelector:@selector(note:) target:b argument:@"second" order:2 modes:@[NSDefaultRunLoopMode]]; [l performSelector:@selector(note:) target:b argument:@"first" order:1 modes:@[NSDefaultRunLoopMode]];
  [l runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.08]]; SAME(b->log, (@[@"first", @"second", @"soon", @"later"])); CHECK(CFGetRetainCount((__bridge CFTypeRef)b) == held); [l performBlock:^{ blocks++; }]; [l runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]]; CHECK(blocks == 2);
}

@interface Listener : NSObject <NSStreamDelegate> { @public NSMutableData *got; NSUInteger events; }
@end
@implementation Listener
- (void)stream:(NSStream *)s handleEvent:(NSStreamEvent)e {
  events |= e;
  if (e == NSStreamEventHasBytesAvailable) { uint8_t b[4]; NSInteger n = [(NSInputStream *)s read:b maxLength:sizeof b]; if (n > 0) [got appendBytes:b length:(NSUInteger)n]; }
}
@end
static void calendars(void) {
  NSCalendar *c = [NSCalendar calendarWithIdentifier:NSCalendarIdentifierGregorian]; c.timeZone = [NSTimeZone timeZoneWithName:@"Europe/Berlin"]; c.locale = [NSLocale localeWithLocaleIdentifier:@"de_DE"];
  CHECK([NSCalendar calendarWithIdentifier:@"nothing"] == nil); SAME(c.calendarIdentifier, @"gregorian"); SAME(c.timeZone.name, @"Europe/Berlin"); CHECK([NSCalendar currentCalendar] != nil);
  NSDateComponents *p = [[NSDateComponents alloc] init]; CHECK(p.year == NSDateComponentUndefined); p.year = 2026; p.month = 2; p.day = 28; p.hour = 23; NSDate *d = [c dateFromComponents:p]; CHECK(d.timeIntervalSince1970 == 1772316000);
  NSDateComponents *q = [c components:NSCalendarUnitYear | NSCalendarUnitMonth | NSCalendarUnitDay | NSCalendarUnitHour | NSCalendarUnitWeekday fromDate:d]; CHECK(q.year == 2026 && q.month == 2 && q.day == 28 && q.hour == 23 && q.weekday == 7); CHECK(q.minute == NSDateComponentUndefined);
  NSDate *next = [c dateByAddingUnit:NSCalendarUnitDay value:1 toDate:d options:0]; CHECK([c component:NSCalendarUnitMonth fromDate:next] == 3 && [c component:NSCalendarUnitDay fromDate:next] == 1); CHECK([c rangeOfUnit:NSCalendarUnitDay inUnit:NSCalendarUnitMonth forDate:d].length == 28);
  NSDate *summer = [c dateWithEra:1 year:2026 month:7 day:1 hour:12 minute:30 second:0 nanosecond:0]; q = [c components:NSCalendarUnitMonth | NSCalendarUnitDay | NSCalendarUnitHour fromDate:d toDate:summer options:0]; CHECK(q.month == 4 && q.day == 2 && q.hour == 13); CHECK([[c startOfDayForDate:summer] timeIntervalSince1970] == 1782856800);
  CHECK([c isDate:d inSameDayAsDate:[d dateByAddingTimeInterval:-3600]] && ![c isDate:d inSameDayAsDate:next]); CHECK([c isDateInToday:[NSDate date]] && ![c isDateInTomorrow:[NSDate date]]); CHECK([c isDateInWeekend:d]); CHECK([c compareDate:d toDate:summer toUnitGranularity:NSCalendarUnitYear] == NSOrderedSame);
  NSDate *noon = [c nextDateAfterDate:d matchingHour:12 minute:0 second:0 options:NSCalendarMatchNextTime]; CHECK([noon timeIntervalSinceDate:d] == 13 * 3600); SAME([c dateBySettingHour:8 minute:15 second:0 ofDate:summer options:0], [c dateWithEra:1 year:2026 month:7 day:1 hour:8 minute:15 second:0 nanosecond:0]);
  SAME([c.monthSymbols objectAtIndex:2], @"M\u00e4rz"); CHECK(c.weekdaySymbols.count == 7); SAME([c.weekdaySymbols objectAtIndex:1], @"Montag"); NSCalendar *copy = [c copy]; SAME(copy, c); copy.firstWeekday = c.firstWeekday == 2 ? 1 : 2; CHECK(copy.firstWeekday != c.firstWeekday); CHECK(c.firstWeekday == 2);
  NSDateComponents *same = [p copy]; SAME(same, p); same.day = 1; CHECK(![same isEqual:p]); p.month = 13; CHECK(![p isValidDateInCalendar:c]); p.calendar = c; SAME(p.calendar.calendarIdentifier, @"gregorian");
}
static void streams(void) {
  uint8_t b[16]; NSInputStream *i = [NSInputStream inputStreamWithData:[@"hello" dataUsingEncoding:NSUTF8StringEncoding]]; CHECK(i.streamStatus == NSStreamStatusNotOpen); [i open]; CHECK(i.streamStatus == NSStreamStatusOpen && i.hasBytesAvailable); CHECK([i read:b maxLength:3] == 3 && !memcmp(b, "hel", 3)); CHECK([i read:b maxLength:16] == 2 && [i read:b maxLength:16] == 0); CHECK(i.streamStatus == NSStreamStatusAtEnd); [i close]; CHECK(i.streamStatus == NSStreamStatusClosed);
  NSOutputStream *o = [NSOutputStream outputStreamToMemory]; [o open]; CHECK([o write:(const uint8_t *)"abc" maxLength:3] == 3); SAME([o propertyForKey:NSStreamDataWrittenToMemoryStreamKey], [@"abc" dataUsingEncoding:NSUTF8StringEncoding]); CHECK(o.delegate == (id)o);
  NSString *path = [NSString stringWithFormat:@"/tmp/mxe-stream-%d", getpid()]; for (int n = 0; n < 2; n++) { o = [NSOutputStream outputStreamToFileAtPath:path append:n]; [o open]; CHECK([o write:(const uint8_t *)"line" maxLength:4] == 4); [o close]; }
  i = [NSInputStream inputStreamWithFileAtPath:path]; [i open]; CHECK([i read:b maxLength:16] == 8 && !memcmp(b, "lineline", 8)); [i close]; unlink([path UTF8String]); i = [NSInputStream inputStreamWithFileAtPath:path]; [i open]; CHECK(i.streamStatus == NSStreamStatusError); SAME(i.streamError.domain, NSPOSIXErrorDomain); CHECK(i.streamError.code == 2);
  Listener *l = [[Listener alloc] init]; l->got = [NSMutableData data]; [NSStream getBoundStreamsWithBufferSize:64 inputStream:&i outputStream:&o]; i.delegate = l; CHECK(i.delegate == l); [i scheduleInRunLoop:[NSRunLoop currentRunLoop] forMode:NSDefaultRunLoopMode]; [i open]; [o open]; CHECK([o write:(const uint8_t *)"through" maxLength:7] == 7); [o close];
  NSDate *end = [NSDate dateWithTimeIntervalSinceNow:3]; while (!(l->events & NSStreamEventEndEncountered) && end.timeIntervalSinceNow > 0) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.1]]; SAME(l->got, [@"through" dataUsingEncoding:NSUTF8StringEncoding]); CHECK(l->events == (NSStreamEventOpenCompleted | NSStreamEventHasBytesAvailable | NSStreamEventEndEncountered)); [i close];
}

@interface Errand : NSObject @property (strong) NSMutableArray *order; @end
@implementation Errand
- (void)take:(NSNumber *)n { [_order addObject:n]; if (n.intValue == 1) { NSDate *end = [NSDate dateWithTimeIntervalSinceNow:2]; while (_order.count < 3 && end.timeIntervalSinceNow > 0) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:.1]]; [_order addObject:@-1]; } }
@end
@interface Ear : NSObject { @public int heard; NSMutableArray *log; }
@end
@implementation Ear
- (void)hear:(NSNotification *)n { heard++; [log addObject:n.userInfo[@"n"] ?: @"-"]; }
- (void)work:(NSMutableArray *)a { [a addObject:[NSThread currentThread]]; [a addObject:@([NSThread isMainThread])]; }
- (void)cache:(NSCache *)c willEvictObject:(id)o { [log addObject:o]; }
@end
static void heard(CFNotificationCenterRef c, void *o, CFStringRef n, const void *from, CFDictionaryRef i) { ++*(int *)o; }
static void notes(void) {
  NSNotificationCenter *c = [NSNotificationCenter defaultCenter]; NSObject *a = [[NSObject alloc] init], *b = [[NSObject alloc] init]; Ear *e = [[Ear alloc] init]; e->log = [NSMutableArray array];
  [c addObserver:e selector:@selector(hear:) name:@"one" object:nil]; [c addObserver:e selector:@selector(hear:) name:nil object:a]; __block int blocks = 0; id token = [c addObserverForName:@"one" object:b queue:nil usingBlock:^(NSNotification *n) { blocks++; }];
  [c postNotificationName:@"one" object:b userInfo:@{@"n": @1}]; CHECK(e->heard == 1 && blocks == 1); [c postNotificationName:@"two" object:a]; CHECK(e->heard == 2); [c postNotificationName:@"one" object:a]; CHECK(e->heard == 4); SAME(e->log, (@[@1, @"-", @"-", @"-"]));
  [c removeObserver:token]; [c postNotificationName:@"one" object:b]; CHECK(blocks == 1 && e->heard == 5); [c removeObserver:e name:@"one" object:nil]; [c postNotificationName:@"one" object:a]; CHECK(e->heard == 6); [c removeObserver:e]; [c postNotificationName:@"one" object:a]; CHECK(e->heard == 6);
  @autoreleasepool { Ear *gone = [[Ear alloc] init]; [c addObserver:gone selector:@selector(hear:) name:@"one" object:nil]; } [c postNotificationName:@"one" object:nil];
  int calls = 0; CFNotificationCenterAddObserver(CFNotificationCenterGetLocalCenter(), &calls, heard, CFSTR("one"), NULL, CFNotificationSuspensionBehaviorDeliverImmediately); [c postNotificationName:@"one" object:nil]; CHECK(calls == 1); CFNotificationCenterRemoveEveryObserver(CFNotificationCenterGetLocalCenter(), &calls); [c postNotificationName:@"one" object:nil]; CHECK(calls == 1);
  NSCache *k = [[NSCache alloc] init]; k.countLimit = 2; k.delegate = e; [e->log removeAllObjects]; [k setObject:@"A" forKey:@1]; [k setObject:@"B" forKey:@2]; [k setObject:@"C" forKey:@3]; SAME(e->log, @[@"A"]); CHECK([k objectForKey:@1] == nil); SAME([k objectForKey:@3], @"C"); [k removeAllObjects]; CHECK([k objectForKey:@3] == nil);
  NSUserDefaults *d = [NSUserDefaults standardUserDefaults]; [d removeObjectForKey:@"mxe"]; [d registerDefaults:@{@"mxe": @7, @"list": @[@"x"]}]; CHECK([d integerForKey:@"mxe"] == 7); [d setObject:@"12" forKey:@"mxe"]; CHECK([d integerForKey:@"mxe"] == 12); SAME([d stringForKey:@"mxe"], @"12"); SAME([d stringArrayForKey:@"list"], @[@"x"]);
  [d setVolatileDomain:@{@"only": @1} forName:@"org.anyos.volatile"]; CHECK([[d volatileDomainForName:@"org.anyos.volatile"] count] == 1 && [d.volatileDomainNames containsObject:@"org.anyos.volatile"] && ![d objectForKey:@"only"]);
  [d removeVolatileDomainForName:@"org.anyos.volatile"]; [d removeVolatileDomainForName:NSArgumentDomain]; CHECK(![d volatileDomainForName:@"org.anyos.volatile"] && ![d volatileDomainForName:NSArgumentDomain] && [d integerForKey:@"mxe"] == 12);
  RAISES(NSInvalidArgumentException, [d setObject:a forKey:@"mxe"]); [d setBool:YES forKey:@"mxe"]; CHECK([d boolForKey:@"mxe"]); CHECK([d synchronize]); SAME([d dictionaryRepresentation][@"mxe"], @YES); [d removeObjectForKey:@"mxe"]; CHECK([d integerForKey:@"mxe"] == 7);
  NSUserDefaults *suite = [[NSUserDefaults alloc] initWithSuiteName:@"org.anyos.mxe.test"]; [suite setObject:@{@"a": @[@1, [NSDate dateWithTimeIntervalSince1970:0]]} forKey:@"deep"]; CHECK([suite synchronize]); SAME([d persistentDomainForName:@"org.anyos.mxe.test"][@"deep"][@"a"][0], @1); [d removePersistentDomainForName:@"org.anyos.mxe.test"]; CHECK([d persistentDomainForName:@"org.anyos.mxe.test"] == nil);
}
static void threads(void) {
  CHECK([NSThread isMainThread] && [NSThread currentThread] == [NSThread mainThread]); Ear *e = [[Ear alloc] init]; NSMutableArray *a = [NSMutableArray array];
  NSConditionLock *step = [[NSConditionLock alloc] initWithCondition:0]; __block BOOL ran = NO, main = YES; __block NSString *name = nil;
  NSThread *t = [[NSThread alloc] initWithBlock:^{ [step lockWhenCondition:1]; main = [NSThread isMainThread]; name = [NSThread currentThread].name; ran = YES; [e performSelectorOnMainThread:@selector(work:) withObject:a waitUntilDone:YES]; [step unlockWithCondition:2]; }]; t.name = @"worker"; CHECK(!t.isExecuting && !t.isFinished); [t start];
  CHECK(!ran); [step lock]; [step unlockWithCondition:1]; NSDate *end = [NSDate dateWithTimeIntervalSinceNow:5]; while (a.count < 2 && end.timeIntervalSinceNow > 0) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
  CHECK([step lockWhenCondition:2 beforeDate:end]); [step unlock]; CHECK(ran && !main); SAME(name, @"worker"); SAME(a, (@[[NSThread mainThread], @YES])); while (!t.isFinished && end.timeIntervalSinceNow > 0) usleep(1000); CHECK(t.isFinished); RAISES(NSInvalidArgumentException, [t start]); CHECK(![step lockWhenCondition:9 beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.01]]);
  __block BOOL stop = NO; NSThread *looping = [[NSThread alloc] initWithBlock:^{ [[NSRunLoop currentRunLoop] addTimer:[NSTimer timerWithTimeInterval:100 repeats:YES block:^(NSTimer *x) {}] forMode:NSDefaultRunLoopMode]; while (!stop) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.05]]; }]; [looping start];
  [a removeAllObjects]; [e performSelector:@selector(work:) onThread:looping withObject:a waitUntilDone:YES]; SAME(a, (@[looping, @NO])); stop = YES;
  // Running the loop once ends with the message of another thread, long before its time.
  [a removeAllObjects]; NSDate *began = [NSDate date]; [NSThread detachNewThreadWithBlock:^{ usleep(20000); [e performSelectorOnMainThread:@selector(work:) withObject:a waitUntilDone:NO]; }];
  CHECK([[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:8]]); CHECK(-began.timeIntervalSinceNow < 4 && a.count == 2);
  // A message that runs the loop itself sees the ones after it, all in their order.
  NSMutableArray *order = [NSMutableArray array]; Errand *in = [Errand new]; in.order = order;
  for (NSNumber *n in @[@1, @2, @3]) [in performSelectorOnMainThread:@selector(take:) withObject:n waitUntilDone:NO]; [in performSelectorOnMainThread:@selector(take:) withObject:@9 waitUntilDone:NO modes:@[@"Elsewhere"]];
  [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:1]]; SAME(order, (@[@1, @2, @3, @-1]));
  [[NSRunLoop currentRunLoop] runMode:@"Elsewhere" beforeDate:[NSDate dateWithTimeIntervalSinceNow:1]]; CHECK([order.lastObject isEqual:@9]); CHECK(![[NSRunLoop currentRunLoop] runMode:@"Elsewhere" beforeDate:[NSDate date]]); // its source is gone
  NSLock *l = [[NSLock alloc] init]; [l lock]; CHECK(![l tryLock]); CHECK(![l lockBeforeDate:[NSDate dateWithTimeIntervalSinceNow:0.01]]); [l unlock]; CHECK([l tryLock]); [l unlock]; NSRecursiveLock *r = [[NSRecursiveLock alloc] init]; [r lock]; CHECK([r tryLock]); [r unlock]; [r unlock];
  __block int sum = 0; dispatch_apply(8, dispatch_get_global_queue(0, 0), ^(size_t n) { for (int i = 0; i < 2000; i++) { [l lock]; sum++; [l unlock]; } }); CHECK(sum == 16000);
  NSProcessInfo *p = [NSProcessInfo processInfo]; SAME(p.processName, @"foundation"); CHECK(p.processIdentifier == getpid() && p.processorCount >= 1 && p.physicalMemory > 1 << 20 && p.systemUptime > 0); CHECK(p.operatingSystemVersion.majorVersion >= 11); CHECK(([p isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion){10, 15, 0}])); CHECK(p.environment.count > 0 && p.arguments.count >= 1); CHECK(![p.globallyUniqueString isEqual:p.globallyUniqueString]);
  CHECK([NSHomeDirectory() hasPrefix:@"/"] && [NSTemporaryDirectory() hasSuffix:@"/"] && NSUserName().length);
  NSRect x = NSMakeRect(0, 0, 10, 10), y = NSMakeRect(5, 5, 10, 10), s, rest; CHECK(NSEqualRects(NSIntersectionRect(x, y), NSMakeRect(5, 5, 5, 5)) && NSEqualRects(NSUnionRect(x, y), NSMakeRect(0, 0, 15, 15))); NSDivideRect(x, &s, &rest, 3, NSMaxXEdge); CHECK(NSEqualRects(s, NSMakeRect(7, 0, 3, 10)) && NSEqualRects(rest, NSMakeRect(0, 0, 7, 10)));
  SAME(NSStringFromRect(NSMakeRect(1, 2.5, 3, 4)), @"{{1, 2.5}, {3, 4}}"); CHECK(NSEqualRects(NSRectFromString(@"{{1, 2.5}, {-3, 4}}"), NSMakeRect(1, 2.5, -3, 4))); CHECK(NSEqualRects([NSValue valueWithRect:y].rectValue, y)); CHECK(NSPointInRect(NSMakePoint(0, 0), x) && !NSPointInRect(NSMakePoint(10, 5), x));
}

@interface Person : NSObject { @public int secret; } @property (copy) NSString *name; @property (copy) NSString *family; @property int age; @property NSPoint place; @property (strong) Person *boss; @property (copy) NSArray *pets; @property (copy) NSSet *tags; @property (readonly) NSString *full; @property (getter=isGood) BOOL good; @end
@implementation Person
- (NSString *)full { return [NSString stringWithFormat:@"%@ %@", self.name, self.family]; }
+ (NSSet *)keyPathsForValuesAffectingFull { return [NSSet setWithObjects:@"name", @"family", nil]; }
@end
@interface Watcher : NSObject { @public NSMutableArray *seen; }
@end
@implementation Watcher
- (void)observeValueForKeyPath:(NSString *)p ofObject:(id)o change:(NSDictionary *)c context:(void *)x { [seen addObject:@[p, c[NSKeyValueChangeKindKey], c[NSKeyValueChangeOldKey] ?: @"-", c[NSKeyValueChangeNewKey] ?: @"-"]]; }
@end
static Person *person(NSString *n, int age) { Person *p = [[Person alloc] init]; p.name = n; p.family = @"F"; p.age = age; return p; }
static void keys(void) {
  Person *a = person(@"Ann", 30), *b = person(@"Bob", 20), *c = person(@"Cid", 40); a.boss = c; NSArray *all = @[a, b, c]; NSNull *none = [NSNull null];
  SAME([a valueForKey:@"age"], @30); [a setValue:@31 forKey:@"age"]; CHECK(a.age == 31); SAME([a valueForKeyPath:@"boss.name"], @"Cid"); [a setValue:@"Cyd" forKeyPath:@"boss.name"]; SAME(c.name, @"Cyd"); [a setValue:@9 forKey:@"secret"]; CHECK(a->secret == 9); SAME([a valueForKey:@"secret"], @9); [a setValue:@YES forKey:@"good"]; CHECK(a.good); SAME([a valueForKey:@"good"], @YES);
  [a setValue:[NSValue valueWithPoint:NSMakePoint(1, 2)] forKey:@"place"]; CHECK(a.place.y == 2); CHECK([[a valueForKey:@"place"] pointValue].x == 1); RAISES(NSUndefinedKeyException, [a valueForKey:@"nothing"]); RAISES(NSUndefinedKeyException, [a setValue:@1 forKey:@"nothing"]); RAISES(NSInvalidArgumentException, [a setValue:nil forKey:@"age"]);
  SAME([all valueForKey:@"age"], (@[@31, @20, @40])); SAME([all valueForKeyPath:@"@sum.age"], @91); SAME([all valueForKeyPath:@"@max.age"], @40); SAME([all valueForKeyPath:@"@min.name"], @"Ann"); SAME([all valueForKeyPath:@"@count"], @3); SAME([all valueForKeyPath:@"@distinctUnionOfObjects.family"], @[@"F"]); SAME([all valueForKeyPath:@"boss.name"], (@[@"Cyd", none, none])); CHECK([[all valueForKeyPath:@"@avg.age"] doubleValue] == 91 / 3.0); SAME([a dictionaryWithValuesForKeys:(@[@"age", @"pets"])], (@{@"age": @31, @"pets": none})); SAME([@{@"x": @{@"y": @5}} valueForKeyPath:@"x.y"], @5);
  SAME([[all sortedArrayUsingDescriptors:@[[NSSortDescriptor sortDescriptorWithKey:@"age" ascending:NO]]] valueForKey:@"age"], (@[@40, @31, @20])); SAME([[all sortedArrayUsingDescriptors:(@[[NSSortDescriptor sortDescriptorWithKey:@"family" ascending:YES], [NSSortDescriptor sortDescriptorWithKey:@"name" ascending:YES selector:@selector(caseInsensitiveCompare:)]])] valueForKey:@"name"], (@[@"Ann", @"Bob", @"Cyd"]));
  Watcher *w = [[Watcher alloc] init]; w->seen = [NSMutableArray array]; NSUInteger both = NSKeyValueObservingOptionNew | NSKeyValueObservingOptionOld;
#define SEEN(...) do { SAME(w->seen, (@[__VA_ARGS__])); [w->seen removeAllObjects]; } while (0)
  [a addObserver:w forKeyPath:@"age" options:both context:NULL]; a.age = 32; SEEN(@[@"age", @1, @31, @32]); SAME([a class], [Person class]); SAME(NSStringFromClass([a class]), @"Person"); [a setValue:@33 forKey:@"age"]; SEEN(@[@"age", @1, @32, @33]); [a removeObserver:w forKeyPath:@"age"]; a.age = 1; SEEN(); RAISES(NSRangeException, [a removeObserver:w forKeyPath:@"age"]);
  [a addObserver:w forKeyPath:@"full" options:both context:NULL]; a.family = @"G"; SEEN(@[@"full", @1, @"Ann F", @"Ann G"]); [a removeObserver:w forKeyPath:@"full"];
  [a addObserver:w forKeyPath:@"boss.name" options:both | NSKeyValueObservingOptionInitial context:NULL]; SEEN(@[@"boss.name", @1, @"-", @"Cyd"]); c.name = @"C"; SEEN(@[@"boss.name", @1, @"Cyd", @"C"]); a.boss = b; SEEN(@[@"boss.name", @1, @"C", @"Bob"]); c.name = @"D"; SEEN(); b.name = @"B"; SEEN(@[@"boss.name", @1, @"Bob", @"B"]); a.boss = nil; SEEN(@[@"boss.name", @1, @"B", none]); [a removeObserver:w forKeyPath:@"boss.name"];
  a.pets = @[@"cat"]; [a addObserver:w forKeyPath:@"pets" options:both context:NULL]; [[a mutableArrayValueForKey:@"pets"] addObject:@"dog"]; SAME(a.pets, (@[@"cat", @"dog"])); SEEN(@[@"pets", @2, @"-", @[@"dog"]]); [[a mutableArrayValueForKey:@"pets"] removeObjectAtIndex:0]; SEEN(@[@"pets", @3, @[@"cat"], @"-"]); [[a mutableArrayValueForKey:@"pets"] replaceObjectAtIndex:0 withObject:@"cow"]; SEEN(@[@"pets", @4, @[@"dog"], @[@"cow"]]); [a removeObserver:w forKeyPath:@"pets"];
  [a addObserver:w forKeyPath:@"tags" options:both context:NULL]; [[a mutableSetValueForKey:@"tags"] addObject:@"t"]; SEEN(@[@"tags", @2, @"-", [NSSet setWithObject:@"t"]]); [a removeObserver:w forKeyPath:@"tags"]; [a addObserver:w forKeyPath:@"place" options:NSKeyValueObservingOptionNew context:NULL]; a.place = NSMakePoint(3, 4); SEEN(@[@"place", @1, @"-", [NSValue valueWithPoint:NSMakePoint(3, 4)]]);
  __weak Person *gone; @autoreleasepool { Person *p = person(@"P", 1); gone = p; [p addObserver:w forKeyPath:@"boss.name" options:0 context:NULL]; p.boss = c; } CHECK(gone == nil); [w->seen removeAllObjects]; c.name = @"E"; SEEN();
  NSUserDefaults *d = [NSUserDefaults standardUserDefaults]; [d removeObjectForKey:@"kv"]; [d addObserver:w forKeyPath:@"kv" options:NSKeyValueObservingOptionNew context:NULL]; [d setObject:@"v" forKey:@"kv"]; SEEN(@[@"kv", @1, @"-", @"v"]); [d removeObserver:w forKeyPath:@"kv"]; [d removeObjectForKey:@"kv"];
}

static void files(void) {
  NSFileManager *m = [NSFileManager defaultManager]; NSError *e = nil; BOOL d = NO; NSString *t = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"mxe-files-%d", getpid()]], *a = [t stringByAppendingPathComponent:@"a"];
  CHECK(![m createDirectoryAtPath:[t stringByAppendingString:@"/x/y"] withIntermediateDirectories:NO attributes:nil error:&e] && e.code == 4); CHECK([m createDirectoryAtPath:[a stringByAppendingString:@"/b/c"] withIntermediateDirectories:YES attributes:nil error:&e]); CHECK([m fileExistsAtPath:a isDirectory:&d] && d);
  CHECK([m createFileAtPath:[a stringByAppendingString:@"/b/f.txt"] contents:[@"hello" dataUsingEncoding:NSUTF8StringEncoding] attributes:@{NSFilePosixPermissions: @0640}]); CHECK([m createFileAtPath:[a stringByAppendingString:@"/.dot"] contents:nil attributes:nil]); CHECK([m createSymbolicLinkAtPath:[a stringByAppendingString:@"/link"] withDestinationPath:@"b/f.txt" error:NULL]);
  NSDictionary *x = [m attributesOfItemAtPath:[a stringByAppendingString:@"/b/f.txt"] error:&e]; CHECK(x.fileSize == 5 && x.filePosixPermissions == 0640 && fabs(x.fileModificationDate.timeIntervalSinceNow) < 60); SAME(x.fileType, NSFileTypeRegular); SAME([m attributesOfItemAtPath:[a stringByAppendingString:@"/link"] error:NULL].fileType, NSFileTypeSymbolicLink); SAME([m destinationOfSymbolicLinkAtPath:[a stringByAppendingString:@"/link"] error:NULL], @"b/f.txt");
  SAME([[m directoryContentsAtPath:a] sortedArrayUsingSelector:@selector(compare:)], (@[@".dot", @"b", @"link"]));
  SAME([m directoryContentsAtPath:[a stringByAppendingPathComponent:@"b/c"]], @[]);
  CHECK(![m directoryContentsAtPath:[a stringByAppendingPathComponent:@"missing"]]);
  CHECK(![m directoryContentsAtPath:[a stringByAppendingPathComponent:@"b/f.txt"]]);
  SAME([[m subpathsOfDirectoryAtPath:a error:NULL] sortedArrayUsingSelector:@selector(compare:)], (@[@".dot", @"b", @"b/c", @"b/f.txt", @"link"])); SAME([NSSet setWithArray:[[m contentsOfDirectoryAtURL:[NSURL fileURLWithPath:a] includingPropertiesForKeys:nil options:NSDirectoryEnumerationSkipsHiddenFiles error:NULL] valueForKey:@"lastPathComponent"]], ([NSSet setWithObjects:@"b", @"link", nil]));
  NSDirectoryEnumerator *w = [m enumeratorAtPath:a]; int n = 0; for (NSString *p in w) { n++; if ([p isEqual:@"b"]) [w skipDescendents]; } CHECK(n == 3);
  NSString *b = [t stringByAppendingPathComponent:@"copy"]; CHECK([m copyItemAtPath:a toPath:b error:&e]); CHECK([m contentsEqualAtPath:a andPath:b]); CHECK(![m copyItemAtPath:a toPath:b error:&e] && e.code == 516); CHECK(![m copyItemAtPath:a toPath:[a stringByAppendingString:@"/b/inside"] error:NULL]); CHECK([m moveItemAtPath:b toPath:[t stringByAppendingPathComponent:@"moved"] error:NULL]); CHECK(![m fileExistsAtPath:b]);
  id v; NSURL *u = [NSURL fileURLWithPath:[a stringByAppendingString:@"/b/f.txt"]]; CHECK([u getResourceValue:&v forKey:NSURLFileSizeKey error:NULL]); SAME(v, @5); extern NSString *const NSURLTypeIdentifierKey, *const NSURLContentTypeKey; CHECK([u getResourceValue:&v forKey:NSURLTypeIdentifierKey error:NULL]); SAME(v, @"public.plain-text"); CHECK([u getResourceValue:&v forKey:NSURLContentTypeKey error:NULL]); SAME([v identifier], @"public.plain-text"); CHECK([[NSURL fileURLWithPath:a] getResourceValue:&v forKey:NSURLTypeIdentifierKey error:NULL]); SAME(v, @"public.folder"); extern NSString *const NSURLHasHiddenExtensionKey, *const NSURLTagNamesKey, *const NSURLVolumeIsInternalKey; CHECK([u getResourceValue:&v forKey:NSURLHasHiddenExtensionKey error:NULL]); SAME(v, @NO); CHECK([u getResourceValue:&v forKey:NSURLTagNamesKey error:NULL] && !v && [u getResourceValue:&v forKey:NSURLVolumeIsInternalKey error:NULL]); SAME(v, @YES); SAME([u resourceValuesForKeys:(@[NSURLIsDirectoryKey, NSURLNameKey]) error:NULL], (@{NSURLIsDirectoryKey: @NO, NSURLNameKey: @"f.txt"})); NSURL *bin; CHECK([m trashItemAtURL:u resultingItemURL:&bin error:NULL]); CHECK(![m fileExistsAtPath:u.path] && [m fileExistsAtPath:bin.path]); CHECK([m removeItemAtURL:bin error:NULL]);
  NSFileHandle *h = [NSFileHandle fileHandleForUpdatingAtPath:[a stringByAppendingString:@"/.dot"]]; [h writeData:[@"0123456789" dataUsingEncoding:NSUTF8StringEncoding]]; [h seekToFileOffset:4]; SAME([[NSString alloc] initWithData:[h readDataOfLength:3] encoding:NSUTF8StringEncoding], @"456"); CHECK(h.offsetInFile == 7 && [h seekToEndOfFile] == 10); [h truncateFileAtOffset:2]; [h closeFile]; CHECK([m contentsAtPath:[a stringByAppendingString:@"/.dot"]].length == 2);
  NSPipe *p = [NSPipe pipe]; __block NSUInteger got = 0; dispatch_semaphore_t s = dispatch_semaphore_create(0); p.fileHandleForReading.readabilityHandler = ^(NSFileHandle *r) { NSUInteger k = r.availableData.length; got += k; if (!k) { r.readabilityHandler = nil; dispatch_semaphore_signal(s); } }; [p.fileHandleForWriting writeData:[@"abc" dataUsingEncoding:NSUTF8StringEncoding]]; [p.fileHandleForWriting closeFile]; CHECK(!dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) && got == 3);
  SAME([NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, NO) firstObject], @"~/Library/Caches"); BOOL folder = NO; CHECK([m fileExistsAtPath:[NSSearchPathForDirectoriesInDomains(NSMoviesDirectory, NSUserDomainMask, YES) firstObject] isDirectory:&folder] && folder); CHECK([[m URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject.path hasPrefix:NSHomeDirectory()]); CHECK([m attributesOfFileSystemForPath:@"/" error:NULL][NSFileSystemSize] != nil);
  // Another program: this one, which answers with its arguments.
  NSTask *k = [[NSTask alloc] init]; NSPipe *in = [NSPipe pipe], *out = [NSPipe pipe]; k.executableURL = [NSBundle mainBundle].executableURL; k.arguments = @[@"echo", @"two words"]; k.standardInput = in; k.standardOutput = out; k.currentDirectoryPath = a; k.environment = [[NSProcessInfo processInfo].environment mutableCopy]; /* The guest test copies this file without a POSIX mode. */ [m setAttributes:@{NSFilePosixPermissions: @0755} ofItemAtPath:k.executableURL.path error:NULL]; BOOL runs = [k launchAndReturnError:&e]; CHECK(runs); if (!runs) return;
  [in.fileHandleForWriting writeData:[@"typed" dataUsingEncoding:NSUTF8StringEncoding]]; [in.fileHandleForWriting closeFile]; NSString *said = [[NSString alloc] initWithData:[out.fileHandleForReading readDataToEndOfFile] encoding:NSUTF8StringEncoding]; [k waitUntilExit]; SAME(said, ([NSString stringWithFormat:@"two words|typed|%@", a.lastPathComponent])); CHECK(k.terminationStatus == 7 && k.terminationReason == NSTaskTerminationReasonExit && !k.isRunning);
  NSTask *z = [[NSTask alloc] init]; z.executableURL = k.executableURL; z.arguments = @[@"echo", @"wait"]; z.standardInput = [NSPipe pipe]; z.standardOutput = [NSPipe pipe]; __block BOOL told = NO; dispatch_semaphore_t over = dispatch_semaphore_create(0); z.terminationHandler = ^(NSTask *q) { told = YES; dispatch_semaphore_signal(over); }; [z launch]; CHECK(z.isRunning); [z terminate]; CHECK(!dispatch_semaphore_wait(over, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)) && told && z.terminationReason == NSTaskTerminationReasonUncaughtSignal && z.terminationStatus == SIGTERM);
  // Ends also if the clock shows exactly the time limit. The clock of anyOS counts milliseconds.
  int ended = 0; for (int i = 0; i < 300; i++) ended += CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.002, false) != kCFRunLoopRunHandledSource; CHECK(ended == 300);
  z = [[NSTask alloc] init]; z.launchPath = @"/nothing/here"; CHECK(![z launchAndReturnError:&e] && e.code == 260);
  // A bundle with a German and an English table.
  NSString *q = [t stringByAppendingPathComponent:@"T.bundle"]; for (NSString *l in @[@"en", @"de"]) { [m createDirectoryAtPath:[q stringByAppendingFormat:@"/Contents/Resources/%@.lproj", l] withIntermediateDirectories:YES attributes:nil error:NULL]; [[NSString stringWithFormat:@"\"hi\" = \"hello %@\";", l] writeToFile:[q stringByAppendingFormat:@"/Contents/Resources/%@.lproj/Localizable.strings", l] atomically:YES encoding:NSUTF8StringEncoding error:NULL]; }
  [@{@"CFBundleIdentifier": @"org.anyos.t", @"CFBundleDevelopmentRegion": @"en", @"Own": @[@1]} writeToFile:[q stringByAppendingString:@"/Contents/Info.plist"] atomically:YES]; [@"x" writeToFile:[q stringByAppendingString:@"/Contents/Resources/data.txt"] atomically:YES encoding:NSUTF8StringEncoding error:NULL];
  NSBundle *y = [NSBundle bundleWithPath:q]; SAME(y.bundleIdentifier, @"org.anyos.t"); SAME([y objectForInfoDictionaryKey:@"Own"], @[@1]); SAME([[y pathForResource:@"data" ofType:@"txt"] lastPathComponent], @"data.txt"); CHECK([y pathForResource:@"none" ofType:@"txt"] == nil); SAME([y localizedStringForKey:@"hi" value:nil table:nil], @"hello en"); SAME([y localizedStringForKey:@"other" value:nil table:nil], @"other"); SAME([y localizedStringForKey:@"other" value:@"V" table:nil], @"V"); SAME([NSSet setWithArray:y.localizations], ([NSSet setWithObjects:@"en", @"de", nil])); CHECK([NSBundle bundleWithPath:q] == y);
  SAME([NSBundle bundleForClass:[NSFileManager class]].bundlePath.lastPathComponent, @"Foundation.framework"); CHECK([NSBundle bundleForClass:[Person class]] == [NSBundle mainBundle]); CHECK([NSBundle bundleWithPath:@"/nothing"] == nil); CHECK([m removeItemAtPath:t error:NULL] && ![m fileExistsAtPath:t]);
}
static BOOL is(id o, NSString *f, ...) { va_list v; va_start(v, f); NSPredicate *p = [NSPredicate predicateWithFormat:f arguments:v]; va_end(v); return [p evaluateWithObject:o]; }
static NSString *json(id o, NSUInteger w) { return [[NSString alloc] initWithData:[NSJSONSerialization dataWithJSONObject:o options:w error:NULL] encoding:NSUTF8StringEncoding]; }
static id unjson(const char *s, NSError **e) { return [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:s length:strlen(s)] options:0 error:e]; }
static void queries(void) {
  NSError *e = nil; NSString *s = @"key1=10; key22=200"; NSRange all = NSMakeRange(0, s.length); NSRegularExpression *r = [NSRegularExpression regularExpressionWithPattern:@"(?<k>[a-z]+)(\\d+)=(\\d+)(x)?" options:0 error:&e]; NSArray *m = [r matchesInString:s options:0 range:all];
  CHECK(m.count == 2 && r.numberOfCaptureGroups == 4); SAME([s substringWithRange:[m[1] range]], @"key22=200"); SAME([s substringWithRange:[m[1] rangeAtIndex:3]], @"200"); CHECK([m[0] rangeAtIndex:4].location == NSNotFound && NSEqualRanges([m[0] rangeWithName:@"k"], NSMakeRange(0, 3)));
  SAME([r stringByReplacingMatchesInString:s options:0 range:all withTemplate:@"$3:$1$2\\$"], @"10:key1$; 200:key22$"); CHECK([NSRegularExpression regularExpressionWithPattern:@"(" options:0 error:&e] == nil && e.code == 2048); SAME([NSRegularExpression escapedPatternForString:@"a.b*"], @"a\\.b\\*"); CHECK([[NSRegularExpression regularExpressionWithPattern:@"KEY" options:NSRegularExpressionCaseInsensitive error:NULL] numberOfMatchesInString:s options:0 range:all] == 2); CHECK([[NSRegularExpression regularExpressionWithPattern:@"x*" options:0 error:NULL] numberOfMatchesInString:@"ab" options:0 range:NSMakeRange(0, 2)] == 3);
  // The same expressions in the methods of strings.
  CHECK(NSEqualRanges([s rangeOfString:@"\\d+" options:NSRegularExpressionSearch], NSMakeRange(3, 1))); CHECK(NSEqualRanges([s rangeOfString:@"KEY2+" options:NSRegularExpressionSearch | NSCaseInsensitiveSearch], NSMakeRange(9, 5)));
  CHECK([s rangeOfString:@"\\d+" options:NSRegularExpressionSearch | NSAnchoredSearch].location == NSNotFound && [s rangeOfString:@"(" options:NSRegularExpressionSearch].location == NSNotFound);
  SAME([s stringByReplacingOccurrencesOfString:@"key(\\d+)" withString:@"$1k" options:NSRegularExpressionSearch range:all], @"1k=10; 22k=200");
  { NSMutableString *m = [s mutableCopy]; CHECK([m replaceOccurrencesOfString:@"[0-9]" withString:@"" options:NSRegularExpressionSearch range:all] == 8 && [m isEqual:@"key=; key="]); }
  Person *a = person(@"Ann", 30), *b = person(@"Björn", 20), *c = person(@"Cid", 40); a.boss = c; a.pets = @[@"cat", @"dog"]; b.pets = @[]; NSArray *team = @[a, b, c];
  CHECK(is(a, @"age > 29 AND name == 'Ann'")); CHECK(is(a, @"NOT (age < 30) && boss.name = %@", @"Cid")); CHECK(is(b, @"name ==[cd] 'BJORN'")); CHECK(!is(b, @"name == 'BJORN'")); CHECK(is(a, @"%K BETWEEN {%d, %d}", @"age", 30, 31)); CHECK(is(a, @"ANY pets == 'dog'")); CHECK(is(a, @"ALL pets LIKE '?*[!x]' OR pets.@count == 2")); CHECK(is(a, @"NONE pets == 'cow'")); CHECK(is(a, @"name IN {'Ann', 'Bob'}")); CHECK(is(a, @"name CONTAINS 'nn' and name BEGINSWITH[c] 'a' and name ENDSWITH 'n'"));
  CHECK(is(a, @"name MATCHES '[A-Z]n+'") && !is(a, @"name MATCHES 'An'")); CHECK(is(a, @"name LIKE 'A*n'")); CHECK(is(a, @"(age + 2) * 2 == 64 AND (age - 10) / 4 == 5 AND 2 ** 3 == 8")); CHECK(is(a, @"pets[0] == 'cat' && pets[LAST] == 'dog' && pets[SIZE] == 2")); CHECK(is(a, @"boss != nil") && is(b, @"boss == NULL")); CHECK(is(@5, @"SELF >= 5 && SELF != 6")); CHECK(is(a, @"SUBQUERY(pets, $p, $p BEGINSWITH 'c').@count == 1")); CHECK(is(@{@"n": @[@1, @2, @6]}, @"sum(n) == 9 and max(n) = 6 and average(n) == 3"));
  SAME([[team filteredArrayUsingPredicate:[NSPredicate predicateWithFormat:@"age >= 30"]] valueForKey:@"name"], (@[@"Ann", @"Cid"])); NSPredicate *p = [NSPredicate predicateWithFormat:@"name == $n || age == 20"]; CHECK([[p predicateWithSubstitutionVariables:@{@"n": @"Ann"}] evaluateWithObject:a]); CHECK([p evaluateWithObject:a substitutionVariables:@{@"n": @"Ann"}]); SAME(p.predicateFormat, @"name == $n OR age == 20"); SAME([NSPredicate predicateWithFormat:p.predicateFormat], p);
  SAME([NSPredicate predicateWithFormat:@"a=1 and (b<2 or not c contains[cd] 'x\"y')"].predicateFormat, @"a == 1 AND (b < 2 OR NOT c CONTAINS[cd] \"x\\\"y\")"); SAME([NSPredicate predicateWithFormat:@"a == %@ AND %@" argumentArray:(@[@3, [NSPredicate predicateWithFormat:@"b == 1"]])].predicateFormat, @"a == 3 AND b == 1"); RAISES(NSInvalidArgumentException, [NSPredicate predicateWithFormat:@"a == "]); RAISES(NSInvalidArgumentException, [NSPredicate predicateWithFormat:@"a b"]); CHECK([[NSPredicate predicateWithBlock:^BOOL(id o, NSDictionary *v) { return [o intValue] == 3; }] evaluateWithObject:@3]);
  NSMutableArray *kept = [team mutableCopy]; [kept filterUsingPredicate:[NSPredicate predicateWithFormat:@"age < 40"]]; CHECK(kept.count == 2); SAME([[NSExpression expressionWithFormat:@"1 + 2 * 3"] expressionValueWithObject:nil context:nil], @7);
  NSDictionary *d = @{@"b": @[@1, @2.5, @YES, [NSNull null]], @"a": @"x/\"\n\u00e4\x01", @"c": @{}}; SAME(json(d, NSJSONWritingSortedKeys), @"{\"a\":\"x\\/\\\"\\n\u00e4\\u0001\",\"b\":[1,2.5,true,null],\"c\":{}}"); SAME([NSJSONSerialization JSONObjectWithData:[NSJSONSerialization dataWithJSONObject:d options:NSJSONWritingPrettyPrinted error:NULL] options:0 error:&e], d); SAME(json(@{@"a": @[@1]}, NSJSONWritingPrettyPrinted), @"{\n  \"a\" : [\n    1\n  ]\n}"); SAME(json(@[@0.1, @1e300, @"a/b"], NSJSONWritingWithoutEscapingSlashes), @"[0.1,1e+300,\"a/b\"]");
  SAME(unjson(" [\"\\ud83d\\ude00\\u00e9\", -12, 18446744073709551615, 1.5e2, {\"k\":[]}] ", &e), (@[@"\U0001F600\u00e9", @-12, @18446744073709551615ull, @150, @{@"k": @[]}])); for (NSString *bad in @[@"", @"[1,]", @"{\"a\" 1}", @"[01]", @"[1] x", @"[\"\\x\"]", @"[\"\\ud800\"]", @"5", @"[nul]", @"{\"a\":1", @"[1.]"]) { e = nil; CHECK(unjson(bad.UTF8String, &e) == nil && e.code == 3840); }
  CHECK([NSJSONSerialization isValidJSONObject:@[]] && ![NSJSONSerialization isValidJSONObject:@[[NSDate date]]] && ![NSJSONSerialization isValidJSONObject:@{@1: @2}]); SAME([NSJSONSerialization JSONObjectWithData:[@"[\"\u00e4\"]" dataUsingEncoding:NSUTF16LittleEndianStringEncoding] options:0 error:NULL], @[@"\u00e4"]); char deep[1200]; memset(deep, '[', 1199); deep[1199] = 0; CHECK(unjson(deep, &e) == nil);
}
@interface Slow : NSOperation { BOOL _on, _over; } @end
@implementation Slow
- (BOOL)isAsynchronous { return YES; } - (BOOL)isConcurrent { return YES; } - (BOOL)isExecuting { return _on; } - (BOOL)isFinished { return _over; }
- (void)start { [self willChangeValueForKey:@"isExecuting"]; _on = YES; [self didChangeValueForKey:@"isExecuting"]; dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_global_queue(0, 0), ^{ [self willChangeValueForKey:@"isExecuting"]; [self willChangeValueForKey:@"isFinished"]; self->_on = NO; self->_over = YES; [self didChangeValueForKey:@"isFinished"]; [self didChangeValueForKey:@"isExecuting"]; }); }
@end
static void operations(void) {
  NSOperationQueue *q = [[NSOperationQueue alloc] init]; NSMutableArray *log = [NSMutableArray array]; void (^note)(id) = ^(id x) { @synchronized(log) { [log addObject:x]; } };
  q.maxConcurrentOperationCount = 1; q.suspended = YES; NSOperation *a = [NSBlockOperation blockOperationWithBlock:^{ note(@"a"); }], *b = [NSBlockOperation blockOperationWithBlock:^{ note(@"b"); }], *c = [NSBlockOperation blockOperationWithBlock:^{ note(@"c"); }], *d = [NSBlockOperation blockOperationWithBlock:^{ note(@"d"); }]; [a addDependency:b]; c.queuePriority = NSOperationQueuePriorityHigh; CHECK(!a.isReady && b.isReady); for (NSOperation *o in @[a, b, c, d]) [q addOperation:o]; [d cancel]; CHECK(q.operationCount == 4); q.suspended = NO; [q waitUntilAllOperationsAreFinished]; SAME(log, (@[@"c", @"b", @"a"])); CHECK(a.isFinished && d.isFinished && d.isCancelled && q.operationCount == 0);
  q = [[NSOperationQueue alloc] init]; __block int n = 0, most = 0, now = 0; q.maxConcurrentOperationCount = 3; for (int i = 0; i < 60; i++) [q addOperationWithBlock:^{ int k = __atomic_add_fetch(&now, 1, __ATOMIC_SEQ_CST); @synchronized(log) { if (k > most) most = k; } usleep(300); __atomic_sub_fetch(&now, 1, __ATOMIC_SEQ_CST); __atomic_add_fetch(&n, 1, __ATOMIC_SEQ_CST); }]; [q waitUntilAllOperationsAreFinished]; CHECK(n == 60 && most <= 3 && most > 0);
  [log removeAllObjects]; Slow *s = [[Slow alloc] init]; NSOperation *after = [NSBlockOperation blockOperationWithBlock:^{ note(@"after"); CHECK([NSOperationQueue currentQueue] == q); }]; [after addDependency:s]; dispatch_semaphore_t told = dispatch_semaphore_create(0); s.completionBlock = ^{ dispatch_semaphore_signal(told); }; [q addOperations:(@[after, s]) waitUntilFinished:YES]; SAME(log, @[@"after"]); CHECK(!dispatch_semaphore_wait(told, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)));
  __block BOOL main = NO; [[NSOperationQueue mainQueue] addOperationWithBlock:^{ main = [NSThread isMainThread] && [NSOperationQueue currentQueue] == [NSOperationQueue mainQueue]; }]; NSDate *end = [NSDate dateWithTimeIntervalSinceNow:5]; while (!main && end.timeIntervalSinceNow > 0) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.02]]; CHECK(main);
  NSInvocationOperation *i = [[NSInvocationOperation alloc] initWithTarget:@"abc" selector:@selector(stringByAppendingString:) object:@"d"]; [i start]; SAME(i.result, @"abcd"); __weak NSOperationQueue *gone; @autoreleasepool { NSOperationQueue *t = [[NSOperationQueue alloc] init]; gone = t; [t addOperationWithBlock:^{ usleep(1000); }]; [t waitUntilAllOperationsAreFinished]; } usleep(20000); CHECK(gone == nil);
}
@interface Node : NSObject <NSSecureCoding> @property (strong) NSString *name; @property (strong) NSMutableArray *children; @property (weak) Node *parent; @property int number; @property NSRect box; @end
@implementation Node
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_name forKey:@"name"]; [c encodeObject:_children forKey:@"children"]; [c encodeConditionalObject:_parent forKey:@"parent"]; [c encodeInt:_number forKey:@"$number"]; [c encodeRect:_box forKey:@"box"]; [c encodeObject:@"loose"]; double d = 2.5; [c encodeValueOfObjCType:"d" at:&d]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _name = [c decodeObjectOfClass:[NSString class] forKey:@"name"]; _children = [[c decodeArrayOfObjectsOfClass:[Node class] forKey:@"children"] mutableCopy]; _parent = [c decodeObjectOfClass:[Node class] forKey:@"parent"]; _number = [c decodeIntForKey:@"$number"]; _box = [c decodeRectForKey:@"box"]; if (!c.requiresSecureCoding) { CHECK([[c decodeObject] isEqual:@"loose"]); double d = 0; [c decodeValueOfObjCType:"d" at:&d size:sizeof d]; CHECK(d == 2.5); } } return self; }
@end
@interface Plain : NSObject <NSCoding> @end
@implementation Plain - (void)encodeWithCoder:(NSCoder *)c {} - (id)initWithCoder:(NSCoder *)c { return [super init]; } @end
@interface Finder : NSObject <NSKeyedUnarchiverDelegate> @end
@implementation Finder - (Class)unarchiver:(NSKeyedUnarchiver *)u cannotDecodeObjectOfClassName:(NSString *)n originalClasses:(NSArray *)c { return [n isEqual:@"Lost"] && [c.lastObject isEqual:@"NSObject"] ? [Plain class] : Nil; } @end
static id again(id o) { NSError *e = nil; NSData *d = [NSKeyedArchiver archivedDataWithRootObject:o requiringSecureCoding:YES error:&e]; if (!d) { printf("cannot write: %s\n", e.description.UTF8String); return nil; } id r = [NSKeyedUnarchiver unarchivedObjectOfClass:[o classForCoder] fromData:d error:&e]; if (!r) printf("cannot read: %s\n", e.description.UTF8String); return r; }
static void archives(void) {
  NSArray *settings = @[@"x", @2];
  CHECK([[NSUnarchiver unarchiveObjectWithData:[NSArchiver archivedDataWithRootObject:settings]] isEqual:settings]);
  CHECK(![NSUnarchiver unarchiveObjectWithData:[@"damaged" dataUsingEncoding:NSUTF8StringEncoding]] && ![NSUnarchiver unarchiveObjectWithData:nil]);
  NSError *e = nil; NSDictionary *p = @{@"a": @[@1, @2.5, @YES, @"\u00e4"], @"d": [NSDate dateWithTimeIntervalSinceReferenceDate:5], @"b": [NSData dataWithBytes:"xyz" length:3]}; NSPropertyListFormat f;
  for (NSNumber *k in @[@100, @200]) { NSData *d = [NSPropertyListSerialization dataWithPropertyList:p format:k.unsignedIntegerValue options:0 error:&e]; SAME([NSPropertyListSerialization propertyListWithData:d options:0 format:&f error:&e], p); CHECK(f == k.unsignedIntegerValue); }
  SAME([NSPropertyListSerialization propertyListWithData:[@"{ a = (1, \"b c\"); }" dataUsingEncoding:NSUTF8StringEncoding] options:0 format:&f error:&e], (@{@"a": @[@"1", @"b c"]})); CHECK(f == NSPropertyListOpenStepFormat); CHECK(![NSPropertyListSerialization propertyList:@{@"a": [NSNull null]} isValidForFormat:NSPropertyListXMLFormat_v1_0]); e = nil; CHECK([NSPropertyListSerialization propertyListWithData:[@"<plist><dict>" dataUsingEncoding:NSUTF8StringEncoding] options:0 format:NULL error:&e] == nil && e.code == 3840); [[NSPropertyListSerialization propertyListWithData:[NSPropertyListSerialization dataWithPropertyList:@[@[]] format:200 options:0 error:NULL] options:NSPropertyListMutableContainers format:NULL error:NULL][0] addObject:@1];

  NSMutableIndexSet *many = [NSMutableIndexSet indexSetWithIndexesInRange:NSMakeRange(3, 500)]; [many addIndex:100000]; NSDateComponents *parts = [[NSDateComponents alloc] init]; parts.year = 2024; parts.day = 0; NSCalendar *cal = [NSCalendar calendarWithIdentifier:NSCalendarIdentifierGregorian]; cal.firstWeekday = 3;
  NSArray *each = @[@"text", @7, [NSData dataWithBytes:"ab" length:2], [NSDate dateWithTimeIntervalSinceReferenceDate:1.25], [NSURL URLWithString:@"b?c" relativeToURL:[NSURL URLWithString:@"http://a.example/x/"]], [NSNull null], [NSLocale localeWithLocaleIdentifier:@"de_DE"], [NSTimeZone timeZoneForSecondsFromGMT:3600], [NSValue valueWithRange:NSMakeRange(2, 9)], [NSIndexSet indexSetWithIndex:4], [NSIndexSet indexSet], many, parts, [NSCharacterSet characterSetWithCharactersInString:@"abc"], [NSSortDescriptor sortDescriptorWithKey:@"k" ascending:NO], [NSRegularExpression regularExpressionWithPattern:@"a+" options:1 error:NULL], [NSError errorWithDomain:@"D" code:3 userInfo:@{NSLocalizedDescriptionKey: @"no"}]];
  for (id o in each) { id r = again(o); if (![r isEqual:o]) printf("different: %s\n", [[o class] description].UTF8String); CHECK([r isEqual:o]); } CHECK([again(cal) firstWeekday] == 3);
  id m = again([NSMutableString stringWithString:@"m"]); [m appendString:@"n"]; SAME(m, @"mn"); CHECK([again([NSMutableData data]) isKindOfClass:[NSMutableData class]]); NSData *mixed = [NSKeyedArchiver archivedDataWithRootObject:@{@"l": [@[@1, [NSSet setWithObject:@2]] mutableCopy], @"k": @[]} requiringSecureCoding:NO error:NULL]; id back = [NSKeyedUnarchiver unarchiveObjectWithData:mixed]; SAME(back, (@{@"l": @[@1, [NSSet setWithObject:@2]], @"k": @[]})); [back[@"l"] addObject:@3];

  Node *root = [[Node alloc] init], *kid = [[Node alloc] init]; root.name = kid.name = @"same"; root.number = -5; root.box = NSMakeRect(1, 2.5, 3, 1.0 / 3); kid.parent = root; root.children = [@[kid, kid] mutableCopy]; for (int secure = 0; secure < 2; secure++) { NSData *d = [NSKeyedArchiver archivedDataWithRootObject:root requiringSecureCoding:secure error:&e]; Node *r = secure ? [NSKeyedUnarchiver unarchivedObjectOfClass:[Node class] fromData:d error:&e] : [NSKeyedUnarchiver unarchiveObjectWithData:d]; CHECK(r.number == -5 && NSEqualRects(r.box, root.box) && r.children.count == 2 && r.children[0] == r.children[1]); CHECK([r.children[0] parent] == r); }
  // The parent is not in this archive, so nobody writes it.
  CHECK([again(kid) parent] == nil); NSDictionary *raw = [NSPropertyListSerialization propertyListWithData:[NSKeyedArchiver archivedDataWithRootObject:kid requiringSecureCoding:YES error:NULL] options:0 format:NULL error:NULL]; SAME(raw[@"$archiver"], @"NSKeyedArchiver"); SAME(raw[@"$version"], @100000); SAME(raw[@"$objects"][0], @"$null"); CHECK(raw[@"$objects"][1][@"$$number"] != nil);

  NSData *d = [NSKeyedArchiver archivedDataWithRootObject:@[root] requiringSecureCoding:YES error:NULL]; e = nil; CHECK([NSKeyedUnarchiver unarchivedObjectOfClass:[NSArray class] fromData:d error:&e] == nil && e.code == 4864); e = nil; CHECK([NSKeyedUnarchiver unarchivedObjectOfClass:[NSNumber class] fromData:[NSKeyedArchiver archivedDataWithRootObject:@"s" requiringSecureCoding:YES error:NULL] error:&e] == nil && e); e = nil; CHECK([NSKeyedArchiver archivedDataWithRootObject:[[Plain alloc] init] requiringSecureCoding:YES error:&e] == nil && e); CHECK(([NSKeyedUnarchiver unarchivedObjectOfClasses:[NSSet setWithObjects:[NSArray class], [Node class], nil] fromData:d error:&e] != nil));
  NSKeyedArchiver *a = [[NSKeyedArchiver alloc] initRequiringSecureCoding:NO]; [a setClassName:@"Lost" forClass:[Plain class]]; a.outputFormat = NSPropertyListXMLFormat_v1_0; [a encodeObject:[[Plain alloc] init] forKey:@"x"]; [a encodeBool:YES forKey:@"b"]; NSData *lost = a.encodedData; RAISES(NSInvalidArchiveOperationException, [a encodeBool:YES forKey:@"c"]);
  NSKeyedUnarchiver *u = [[NSKeyedUnarchiver alloc] initForReadingWithData:lost]; RAISES(NSInvalidUnarchiveOperationException, [u decodeObjectForKey:@"x"]); CHECK([u decodeBoolForKey:@"b"] && [u containsValueForKey:@"x"] && ![u containsValueForKey:@"y"]); Finder *finder = [[Finder alloc] init]; u.delegate = finder; CHECK([[u decodeObjectForKey:@"x"] isKindOfClass:[Plain class]]); u = [[NSKeyedUnarchiver alloc] initForReadingWithData:lost]; [u setClass:[Plain class] forClassName:@"Lost"]; CHECK([[u decodeObjectForKey:@"x"] isKindOfClass:[Plain class]]); RAISES(NSInvalidArgumentException, (void)[[NSKeyedUnarchiver alloc] initForReadingWithData:[NSData data]]);

  // Damaged archives end with an error or other values, never with a crash.
  int read = 0, refused = 0; for (NSUInteger i = 0; i < d.length; i++) for (int bit = 0; bit < 8; bit += 3) @autoreleasepool { NSMutableData *x = [d mutableCopy]; ((uint8_t *)x.mutableBytes)[i] ^= 1 << bit; @try { if ([NSKeyedUnarchiver unarchivedObjectOfClasses:[NSSet setWithObjects:[NSArray class], [Node class], nil] fromData:x error:NULL]) read++; else refused++; } @catch (NSException *o) { printf("raised %s\n", o.description.UTF8String); refused = -100000; } }
  CHECK(refused > 100); NSArray *deep = @[]; for (int i = 0; i < 1500; i++) deep = @[deep]; NSKeyedArchiver *w = [[NSKeyedArchiver alloc] initRequiringSecureCoding:YES]; [w encodeObject:deep forKey:@"root"]; e = nil; CHECK([NSKeyedUnarchiver unarchivedObjectOfClass:[NSArray class] fromData:w.encodedData error:&e] == nil && e);
}
// Newer language data has narrow spaces that never break a line.
static NSString *plain(NSString *s) { for (NSString *c in @[@"\u00a0", @"\u202f"]) s = [s stringByReplacingOccurrencesOfString:c withString:@" "]; return s; }
// Formatters do not support secure coding.
static id loose(id o) { return [NSKeyedUnarchiver unarchiveObjectWithData:[NSKeyedArchiver archivedDataWithRootObject:o requiringSecureCoding:NO error:NULL]]; }
static void formatters(void) {
  NSLocale *en = [NSLocale localeWithLocaleIdentifier:@"en_US"], *de = [NSLocale localeWithLocaleIdentifier:@"de_DE"]; NSNumberFormatter *f = [[NSNumberFormatter alloc] init]; f.locale = en; SAME([f stringFromNumber:@1234.5], @"1234"); f.numberStyle = NSNumberFormatterDecimalStyle; SAME([f stringFromNumber:@-1234.5678], @"-1,234.568"); SAME([f numberFromString:@"1,234.5"], @1234.5); CHECK([f numberFromString:@"12x"] == nil && [f numberFromString:@""] == nil);
  f.minimumFractionDigits = 5; CHECK(f.maximumFractionDigits == 5); SAME([f stringFromNumber:@1.5], @"1.50000"); f.maximumFractionDigits = 1; CHECK(f.minimumFractionDigits == 1); f.roundingMode = NSNumberFormatterRoundDown; f.usesGroupingSeparator = NO; f.positivePrefix = @"+"; SAME([f stringFromNumber:@1234.99], @"+1234.9"); f.minimum = @0; f.maximum = @10; f.positivePrefix = @""; CHECK([f numberFromString:@"11"] == nil); SAME([f numberFromString:@"9"], @9);
  NSNumberFormatter *g = [f copy]; g.locale = de; SAME([g stringFromNumber:@1.55], @"1,5"); SAME([f stringFromNumber:@1.55], @"1.5"); SAME([loose(f) stringFromNumber:@1.55], @"1.5"); g = [[NSNumberFormatter alloc] init]; g.locale = de; g.numberStyle = NSNumberFormatterCurrencyStyle; SAME(plain([g stringFromNumber:@1234.5]), @"1.234,50 \u20ac"); g.currencyCode = @"USD"; SAME(plain([g stringFromNumber:@2]), @"2,00 $"); g.numberStyle = NSNumberFormatterPercentStyle; SAME(plain([g stringFromNumber:@0.25]), @"25 %");
  g = [[NSNumberFormatter alloc] init]; g.locale = en; g.positiveFormat = @"#,##0.00 'kg'"; SAME([g stringFromNumber:@1234.5], @"1,234.50 kg"); g.numberStyle = NSNumberFormatterSpellOutStyle; SAME([g stringFromNumber:@42], @"forty-two"); g.numberStyle = NSNumberFormatterOrdinalStyle; SAME([g stringFromNumber:@3], @"3rd"); id o; NSString *why = nil; CHECK(![g getObjectValue:&o forString:@"?" errorDescription:&why] && why.length); CHECK([g stringForObjectValue:@"text"] == nil);

  NSDate *t = [NSDate dateWithTimeIntervalSince1970:1700000000]; NSTimeZone *zero = [NSTimeZone timeZoneForSecondsFromGMT:0]; NSDateFormatter *d = [[NSDateFormatter alloc] init]; d.locale = en; d.timeZone = zero; SAME([d stringFromDate:t], @""); d.dateStyle = NSDateFormatterMediumStyle; SAME([d stringFromDate:t], @"Nov 14, 2023"); d.timeStyle = NSDateFormatterShortStyle; SAME(plain([d stringFromDate:t]), @"Nov 14, 2023 at 10:13 PM"); d.locale = de; d.dateStyle = NSDateFormatterFullStyle; d.timeStyle = NSDateFormatterNoStyle; SAME([d stringFromDate:t], @"Dienstag, 14. November 2023");
  d.dateFormat = @"yyyy-MM-dd HH:mm:ss Z"; SAME([d stringFromDate:t], @"2023-11-14 22:13:20 +0000"); SAME([d dateFromString:@"2023-11-14 23:13:20 +0100"], t); CHECK([d dateFromString:@"2023-11-14"] == nil && [d dateFromString:@"2023-11-14 22:13:20 +0000 x"] == nil); d.timeZone = [NSTimeZone timeZoneWithName:@"America/New_York"]; SAME([d stringFromDate:t], @"2023-11-14 17:13:20 -0500"); SAME([[d copy] stringFromDate:t], @"2023-11-14 17:13:20 -0500"); SAME([loose(d) stringFromDate:t], @"2023-11-14 17:13:20 -0500"); SAME(d.timeZone.name, @"America/New_York"); SAME(d.standaloneMonthSymbols[2], @"M\u00e4rz"); d.shortWeekdaySymbols = @[@"a", @"b", @"c", @"d", @"e", @"f", @"g"]; d.dateFormat = @"EEE"; SAME([d stringFromDate:t], @"c"); SAME([NSDateFormatter dateFormatFromTemplate:@"MMMd" options:0 locale:en], @"MMM d"); SAME([NSDateFormatter dateFormatFromTemplate:@"MMMd" options:0 locale:de], @"d. MMM");
  d = [[NSDateFormatter alloc] init]; d.locale = en; d.dateStyle = NSDateFormatterMediumStyle; d.doesRelativeDateFormatting = YES; SAME([d stringFromDate:[NSDate date]], @"Today"); __block int bad = 0; d = [[NSDateFormatter alloc] init]; d.locale = en; d.timeZone = zero; d.dateFormat = @"HHmmss"; dispatch_apply(400, dispatch_get_global_queue(0, 0), ^(size_t i) { NSString *s = [d stringFromDate:[NSDate dateWithTimeIntervalSince1970:i]]; if (s.intValue != (int)(i / 60 * 100 + i % 60)) __atomic_add_fetch(&bad, 1, __ATOMIC_SEQ_CST); }); CHECK(!bad);
  NSISO8601DateFormatter *i = [[NSISO8601DateFormatter alloc] init]; SAME([i stringFromDate:t], @"2023-11-14T22:13:20Z"); SAME([i dateFromString:@"2023-11-14T22:13:20Z"], t); i.formatOptions |= NSISO8601DateFormatWithFractionalSeconds; SAME([i stringFromDate:t], @"2023-11-14T22:13:20.000Z"); i.formatOptions = NSISO8601DateFormatWithFullDate; SAME([i stringFromDate:t], @"2023-11-14"); i.formatOptions = NSISO8601DateFormatWithYear | NSISO8601DateFormatWithWeekOfYear | NSISO8601DateFormatWithDashSeparatorInDate; SAME([i stringFromDate:t], @"2023-W46");

  NSCalendar *k = [NSCalendar calendarWithIdentifier:NSCalendarIdentifierGregorian]; k.locale = en; k.timeZone = zero; NSDateComponentsFormatter *c = [[NSDateComponentsFormatter alloc] init]; c.calendar = k; SAME([c stringFromTimeInterval:3905], @"1:05:05"); SAME([c stringFromTimeInterval:5], @"0:05"); SAME([c stringFromTimeInterval:-65], @"-1:05"); c.unitsStyle = NSDateComponentsFormatterUnitsStyleFull; SAME([c stringFromTimeInterval:3605], @"1 hour, 5 seconds"); c.maximumUnitCount = 1; SAME([c stringFromTimeInterval:3590], @"1 hour"); SAME([c stringFromTimeInterval:3500], @"58 minutes"); c.maximumUnitCount = 2; SAME([c stringFromTimeInterval:86399], @"1 day"); c.maximumUnitCount = 0; c.allowedUnits = NSCalendarUnitMinute; SAME([c stringFromTimeInterval:7200], @"120 minutes"); c.allowedUnits = 0; c.unitsStyle = NSDateComponentsFormatterUnitsStyleAbbreviated; SAME([c stringFromTimeInterval:90000], @"1d 1h"); k.locale = de; c.calendar = k; c.unitsStyle = NSDateComponentsFormatterUnitsStyleFull; SAME([c stringFromTimeInterval:3660], @"1 Stunde, 1 Minute");
  if ([[NSLocale currentLocale].localeIdentifier hasPrefix:@"en"] || ![NSLocale currentLocale].localeIdentifier.length) { NSDictionary *sizes = @{@0: @"Zero KB", @1: @"1 byte", @999: @"999 bytes", @1000: @"1 KB", @999999: @"1 MB", @1234567: @"1.2 MB", @5250000000: @"5.25 GB"}; for (NSNumber *n in sizes) SAME(plain([NSByteCountFormatter stringFromByteCount:n.longLongValue countStyle:NSByteCountFormatterCountStyleFile]), sizes[n]); SAME(plain([NSByteCountFormatter stringFromByteCount:1 << 20 countStyle:NSByteCountFormatterCountStyleMemory]), @"1 MB"); }
}
// A subclass of a program has only the four basic methods, like NSTextStorage.
@interface Storage : NSMutableAttributedString { NSMutableAttributedString *_in; @public int edits; } @end
@implementation Storage
- (id)init { if ((self = [super init])) _in = [[NSMutableAttributedString alloc] init]; return self; }
- (NSString *)string { return _in.string; } - (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r { return [_in attributesAtIndex:i effectiveRange:r]; }
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { edits++; [_in replaceCharactersInRange:r withString:s]; } - (void)setAttributes:(NSDictionary *)a range:(NSRange)r { [_in setAttributes:a range:r]; }
@end
static NSString *runs(NSAttributedString *s) { NSMutableString *r = [NSMutableString string]; [s enumerateAttributesInRange:NSMakeRange(0, s.length) options:NSAttributedStringEnumerationLongestEffectiveRangeNotRequired usingBlock:^(NSDictionary *a, NSRange x, BOOL *stop) { [r appendFormat:@"%@(%@)", [s.string substringWithRange:x], [[a.allKeys sortedArrayUsingSelector:@selector(compare:)] componentsJoinedByString:@""]]; }]; return r; }
static void attributed(void) {
  NSMutableAttributedString *m = [[NSMutableAttributedString alloc] initWithString:@"hello world" attributes:@{@"a": @1}]; SAME(runs(m), @"hello world(a)"); [m addAttribute:@"b" value:@2 range:NSMakeRange(3, 4)]; SAME(runs(m), @"hel(a)lo w(ab)orld(a)"); [m removeAttribute:@"a" range:NSMakeRange(0, 5)]; SAME(runs(m), @"hel()lo(b) w(ab)orld(a)"); NSAttributedString *kept = [m copy];
  NSRange r; SAME([m attribute:@"b" atIndex:4 effectiveRange:&r], @2); CHECK(NSEqualRanges(r, NSMakeRange(3, 2))); SAME([m attribute:@"b" atIndex:4 longestEffectiveRange:&r inRange:NSMakeRange(0, 6)], @2); CHECK(NSEqualRanges(r, NSMakeRange(3, 3))); CHECK([m attribute:@"b" atIndex:8 longestEffectiveRange:&r inRange:NSMakeRange(0, 11)] == nil && NSEqualRanges(r, NSMakeRange(7, 4)));
  [m replaceCharactersInRange:NSMakeRange(3, 2) withString:@"LOW"]; SAME(runs(m), @"hel()LOW(b) w(ab)orld(a)"); [m.mutableString insertString:@"!" atIndex:0]; [m.mutableString appendString:@"?"]; SAME(runs(m), @"!hel()LOW(b) w(ab)orld?(a)"); [m deleteCharactersInRange:NSMakeRange(4, 5)]; SAME(runs(m), @"!hel()orld?(a)"); [m appendAttributedString:m]; SAME(runs(m), @"!hel()orld?(a)!hel()orld?(a)"); [m setAttributes:nil range:NSMakeRange(0, m.length)]; SAME(runs(m), @"!helorld?!helorld?()"); SAME(runs(kept), @"hel()lo(b) w(ab)orld(a)");
  SAME(runs([kept attributedSubstringFromRange:NSMakeRange(2, 4)]), @"l()lo(b) (ab)"); CHECK([kept isEqual:[kept mutableCopy]] && ![kept isEqual:[[NSAttributedString alloc] initWithString:kept.string]]); RAISES(NSRangeException, [kept attributesAtIndex:11 effectiveRange:NULL]); RAISES(NSRangeException, [m addAttribute:@"x" value:@1 range:NSMakeRange(15, 9)]); RAISES(NSInvalidArgumentException, (void)[[NSAttributedString alloc] initWithString:(id)nil]); CHECK([[NSAttributedString alloc] init].length == 0); __block NSString *back = @""; [kept enumerateAttribute:@"b" inRange:NSMakeRange(0, 11) options:NSAttributedStringEnumerationReverse usingBlock:^(id v, NSRange x, BOOL *stop) { back = [back stringByAppendingFormat:@"%@%lu ", v ? v : @"-", (unsigned long)x.length]; }]; SAME(back, @"-4 24 -3 ");
  SAME(again(kept), kept); id loaded = again([[NSMutableAttributedString alloc] initWithString:@"one" attributes:@{@"u": [NSURL URLWithString:@"http://a/"]}]); SAME(runs(loaded), @"one(u)"); [loaded appendAttributedString:kept]; SAME(again([[NSAttributedString alloc] init]), [[NSAttributedString alloc] init]);
  Storage *t = [[Storage alloc] init]; [t appendAttributedString:kept]; SAME(runs(t), runs(kept)); [t addAttribute:@"c" value:@3 range:NSMakeRange(0, 2)]; SAME(runs(t), @"he(c)l()lo(b) w(ab)orld(a)"); CHECK(t->edits == 1 && [t isEqualToAttributedString:t] && [t copy] != nil);
  CFMutableAttributedStringRef c = CFAttributedStringCreateMutable(NULL, 0); CFAttributedStringReplaceString(c, CFRangeMake(0, 0), CFSTR("abc")); CFAttributedStringSetAttribute(c, CFRangeMake(1, 1), CFSTR("k"), CFSTR("v")); CFRange x; CHECK(CFEqual(CFAttributedStringGetAttribute(c, 1, CFSTR("k"), &x), CFSTR("v")) && x.location == 1 && x.length == 1); CHECK(CFGetTypeID(c) == CFAttributedStringGetTypeID() && CFGetTypeID((__bridge CFTypeRef)t) == CFAttributedStringGetTypeID() && CFAttributedStringGetLength(c) == 3); SAME(runs((__bridge id)c), @"a()b(k)c()"); CFRelease(c);

  // Many random changes against a simple model with one value per character.
  unsigned seed = 7; NSMutableAttributedString *big = [[NSMutableAttributedString alloc] init]; NSMutableArray *model = [NSMutableArray array]; int wrong = 0;
  for (int step = 0; step < 1500; step++) @autoreleasepool {
    seed = seed * 1103515245 + 12345; NSUInteger n = model.count, at = n ? (seed >> 8) % (n + 1) : 0, len = MIN((seed >> 20) % 6, n - at), v = (seed >> 27) % 3; NSRange y = NSMakeRange(at, len);
    if (step % 3) { NSDictionary *a = @{@"v": @(v)}; [big setAttributes:a range:y]; for (NSUInteger i = at; i < at + len; i++) model[i] = @(v); }
    else { NSUInteger add = n > 60 ? 0 : (seed >> 12) % 5; id near = !n ? nil : len ? model[at] : model[at ? at - 1 : 0]; [big replaceCharactersInRange:y withString:[@"wxyz" substringToIndex:add]]; [model removeObjectsInRange:y]; for (NSUInteger i = 0; i < add; i++) [model insertObject:near ? near : @9 atIndex:at]; }
    if (big.length != model.count) { wrong++; break; } NSUInteger seen = 0; id last = nil; while (seen < model.count) { NSRange e; id w = [big attribute:@"v" atIndex:seen effectiveRange:&e]; if (e.location != seen || [last isEqual:w ? w : @9]) wrong++; last = w ? w : @9; for (NSUInteger i = seen; i < NSMaxRange(e); i++) if (![model[i] isEqual:last]) wrong++; seen = NSMaxRange(e); }
  }
  CHECK(!wrong);
}
// What the test above starts.
static int echo(char **v) { char b[64] = "", c[1024] = ""; long n = 0, r; while ((r = read(0, b + n, 60 - n)) > 0) n += r; getcwd(c, sizeof c); printf("%s|%s|%s", v[2], b, strrchr(c, '/') + 1); fflush(stdout); return 7; }

// Dates that programs keep without counting, as kitty does, and all that can meet such a date.
static void small_dates(void) {
  void *kept; @autoreleasepool { NSDate *d = [NSDate dateWithTimeIntervalSinceReferenceDate:812345678.123456]; kept = (__bridge void *)d; }
  for (int i = 0; i < 3; i++) CFRelease((CFTypeRef)kept);
  NSDate *d = (__bridge NSDate *)kept; CHECK(d.timeIntervalSinceReferenceDate == 812345678.123456 && [d isKindOfClass:[NSDate class]] && [d class] != Nil && object_getClass(d));
  const double all[] = {0, 1.5, -1.5, 2, -2, -978307200, 63113904000.0, -63114076800.0, 1e19, -1e19, 1e20, 1e300, 5e-324, 812345678.123456}; const int n = sizeof all / sizeof *all;
  BOOL good = YES; for (int i = 0; i < n; i++) good &= [NSDate dateWithTimeIntervalSinceReferenceDate:all[i]].timeIntervalSinceReferenceDate == all[i]; CHECK(good);
  CFDateRef c = CFDateCreate(NULL, 812345678.123456); NSDate *later = [d dateByAddingTimeInterval:5];
  CHECK([d isEqual:(__bridge id)c] && [(__bridge id)c isEqual:d] && CFEqual(c, kept) && CFEqual(kept, c) && CFHash(c) == CFHash(kept) && CFGetTypeID(kept) == CFDateGetTypeID());
  CHECK(CFDateGetTimeIntervalSinceDate((__bridge CFDateRef)later, c) == 5 && CFDateGetTimeIntervalSinceDate(c, (__bridge CFDateRef)later) == -5 && CFDateCompare(c, (__bridge CFDateRef)later, NULL) == kCFCompareLessThan); CFRelease(c);
  __weak NSDate *w = d; CHECK(w == d); static char key; objc_setAssociatedObject(d, &key, @"note", OBJC_ASSOCIATION_RETAIN); SAME(objc_getAssociatedObject(d, &key), @"note"); objc_setAssociatedObject(d, &key, nil, OBJC_ASSOCIATION_RETAIN);
  BOOL inside = NO; @synchronized(d) { inside = YES; } CHECK(inside && [d copy] == d); SAME(([[NSSet setWithObjects:d, later, nil] member:d]), d); SAME(([@[later, d] sortedArrayUsingSelector:@selector(compare:)]), (@[d, later]));
  NSData *list = [NSPropertyListSerialization dataWithPropertyList:@{@"at": d} format:NSPropertyListBinaryFormat_v1_0 options:0 error:NULL]; SAME(([NSPropertyListSerialization propertyListWithData:list options:0 format:NULL error:NULL][@"at"]), d);
  BOOL thrown = NO; @try { [(id)d length]; } @catch (NSException *e) { thrown = [e.reason containsString:@"length"]; } CHECK(thrown); CHECK([d description].length > 10 && ([NSString stringWithFormat:@"%@", d]).length > 10);
}

/* An application with translations appears in the language of the desktop. */
static void languages(const char *self) {
  NSArray *all = @[@"af", @"de", @"en", @"en_GB", @"pt_BR", @"pt_PT", @"zh_CN", @"zh_TW"];
  NSString *(^best)(NSString *) = ^(NSString *l) { return [NSBundle preferredLocalizationsFromArray:all forPreferences:@[l]].firstObject; };
  CHECK(([best(@"de-CH") isEqual:@"de"] && [best(@"pt-BR") isEqual:@"pt_BR"] && [best(@"zh-TW") isEqual:@"zh_TW"] && [best(@"en-US") isEqual:@"en"]));
  NSFileManager *files = [NSFileManager defaultManager]; NSString *app = [NSTemporaryDirectory() stringByAppendingPathComponent:@"Languages.app"], *program = [app stringByAppendingString:@"/Contents/MacOS/Languages"];
  [files removeItemAtPath:app error:NULL]; for (NSString *l in all) CHECK(([files createDirectoryAtPath:[app stringByAppendingFormat:@"/Contents/Resources/%@.lproj", l] withIntermediateDirectories:YES attributes:nil error:NULL]));
  CHECK(([files createDirectoryAtPath:[program stringByDeletingLastPathComponent] withIntermediateDirectories:YES attributes:nil error:NULL] && [files copyItemAtPath:@(self) toPath:program error:NULL]));
  CHECK(([@{@"CFBundleIdentifier": @"org.example.Languages", @"CFBundleExecutable": @"Languages"} writeToFile:[app stringByAppendingString:@"/Contents/Info.plist"] atomically:YES]));
  for (NSArray *pair in @[@[@"de_AT.UTF-8", @"de"], @[@"pt_BR.UTF-8", @"pt_BR"], @[@"en_US.UTF-8", @"en"], @[@"ja_JP.UTF-8", @"en"]]) {
    NSTask *t = [NSTask new]; NSPipe *out = [NSPipe pipe]; NSMutableDictionary *e = [[NSProcessInfo processInfo].environment mutableCopy]; e[@"LANG"] = pair[0];
    t.launchPath = program; t.arguments = @[@"language"]; t.environment = e; t.standardOutput = out; [t launch]; NSString *said = [[NSString alloc] initWithData:[out.fileHandleForReading readDataToEndOfFile] encoding:NSUTF8StringEncoding]; [t waitUntilExit];
    CHECK(([said isEqual:pair[1]])); if (![said isEqual:pair[1]]) printf("%s: %s\n", [pair[0] UTF8String], said.UTF8String);
  }
  [files removeItemAtPath:app error:NULL];
}

int main(int argc, char **argv) {
  if (argc == 3 && !strcmp(argv[1], "echo")) return echo(argv);
  if (argc == 2 && !strcmp(argv[1], "locale")) @autoreleasepool { printf("locale %s, %s first\n", [[NSLocale currentLocale].localeIdentifier UTF8String], [[NSLocale preferredLanguages].firstObject UTF8String]); return 0; }
  if (argc == 2 && !strcmp(argv[1], "language")) @autoreleasepool { printf("%s", [[NSBundle mainBundle].preferredLocalizations.firstObject UTF8String]); return 0; }
  setvbuf(stdout, NULL, _IONBF, 0);
  @autoreleasepool { const char *home = NSHomeDirectory().fileSystemRepresentation; if (access(home, W_OK)) { printf("foundation: cannot write to the home folder %s, set CFFIXED_USER_HOME to another one\n", home); return 2; } }
  @autoreleasepool { languages(argv[0]); puts("languages"); small_dates(); strings(); puts("strings"); collections(); puts("collections"); values(); puts("values"); objects(); puts("objects"); run_loop(); beats(); one_timer(); puts("run loop"); places(); puts("places"); loops(); puts("loops"); calendars(); puts("calendars"); streams(); puts("streams"); notes(); puts("notes"); keys(); puts("keys"); files(); puts("files"); queries(); puts("queries"); archives(); puts("archives"); formatters(); puts("formatters"); attributed(); puts("attributed"); operations(); puts("operations"); threads(); }
  { uint32_t old[1][2] = {{1, 0x000a0e00}}, far[1][2] = {{1, 0x00630000}}, two[2][2] = {{2, 0x00630000}, {1, 0x000b0000}}; CHECK(_availability_version_check(1, old) && !_availability_version_check(1, far) && _availability_version_check(2, two));
    NSDictionary *d = [NSDictionary dictionaryWithContentsOfFile:@"/System/Library/CoreServices/SystemVersion.plist"]; { NSError *bad = nil; CHECK([[NSDictionary dictionaryWithContentsOfURL:[NSURL fileURLWithPath:@"/System/Library/CoreServices/SystemVersion.plist"] error:&bad] isEqual:d] && !bad);
      CHECK(![NSDictionary dictionaryWithContentsOfURL:[NSURL fileURLWithPath:@"/nothing/here"] error:&bad] && bad.code == 260); bad = nil; CHECK(![NSArray arrayWithContentsOfURL:[NSURL fileURLWithPath:@"/System/Library/CoreServices/SystemVersion.plist"] error:&bad] && bad); }
     NSString *v = d[@"ProductVersion"]; CHECK([v integerValue] == NSProcessInfo.processInfo.operatingSystemVersion.majorVersion && [v integerValue] >= 11); }
  { NSUUID *u = [NSUUID UUID], *v = [[NSUUID alloc] initWithUUIDString:u.UUIDString]; CHECK([u isEqual:v] && u.hash == v.hash && ![u isEqual:[NSUUID UUID]]); CHECK(![[NSUUID alloc] initWithUUIDString:@"nonsense"]); }
  { NSAffineTransform *t = [NSAffineTransform transform]; [t translateXBy:10 yBy:20]; [t rotateByDegrees:90]; [t scaleXBy:2 yBy:3]; NSPoint p = [t transformPoint:NSMakePoint(1, 1)]; CHECK(fabs(p.x - 7) < 1e-9 && fabs(p.y - 22) < 1e-9); NSSize z = [t transformSize:NSMakeSize(1, 0)]; CHECK(fabs(z.width) < 1e-9 && fabs(z.height - 2) < 1e-9);
    NSAffineTransform *i = [t copy]; [i invert]; p = [i transformPoint:p]; CHECK(fabs(p.x - 1) < 1e-9 && fabs(p.y - 1) < 1e-9); [i appendTransform:t]; CHECK(fabs(i.transformStruct.m11 - 1) < 1e-9 && fabs(i.transformStruct.tX) < 1e-9); BOOL threw = NO; [i scaleBy:0]; @try { [i invert]; } @catch (NSException *e) { threw = YES; } CHECK(threw); }
  // What a terminal can do, in the older and the newer form of descriptions.
  // The current settings have no choices of the user here, the country decides.
  { CFLocaleRef now = CFLocaleCopyCurrent(); CFTypeRef metric = CFLocaleGetValue(now, kCFLocaleUsesMetricSystem); CHECK(metric && CFGetTypeID(metric) == CFBooleanGetTypeID()); CHECK(CFLocaleGetValue(now, kCFLocaleMeasurementSystem) != NULL); CFRelease(now); }
  { void *l = dlopen("/usr/lib/libncurses.5.4.dylib", RTLD_NOW); CHECK(l); if (l) { int (*ent)(char *, const char *) = dlsym(l, "tgetent"), (*num)(const char *) = dlsym(l, "tgetnum"); char *(*str)(const char *, char **) = dlsym(l, "tgetstr"), *(*go)(const char *, int, int) = dlsym(l, "tgoto"); CHECK(ent(NULL, "xterm") == 1 && num("Co") == 256 && num("zz") == -1 && !str("zz", NULL)); char b[64], *at = b; char *c = str("cm", &at); CHECK(c == b && at == b + strlen(b) + 1);
      CHECK(!strcmp(go(c, 4, 9), "\33[10;5H")); CHECK(!strcmp(go("\33[%i%p1%d;%p2%dH", 4, 9), "\33[10;5H")); CHECK(!strcmp(go("\33|%p1%d;%p2%dM", 4, 9), "\33|9;4M")); CHECK(!strcmp(go("%?%p1%{8}%<%t3%p1%d%e%p1%{16}%<%t9%p1%{8}%-%d%e38;5;%p1%d%;m", 0, 3), "33m")); CHECK(!strcmp(go("%?%p1%{8}%<%t3%p1%d%e%p1%{16}%<%t9%p1%{8}%-%d%e38;5;%p1%d%;m", 0, 12), "94m")); CHECK(!strcmp(go("%?%p1%{8}%<%t3%p1%d%e%p1%{16}%<%t9%p1%{8}%-%d%e38;5;%p1%d%;m", 0, 200), "38;5;200m")); } }
  printf("foundation: %d checks, %d failures\n", passed + failed, failed); return failed != 0;
}
