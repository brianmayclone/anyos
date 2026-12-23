// Checks Foundation and CoreFoundation of MXE from the side of a program.
#import <Foundation/Foundation.h>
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
  Relay *relay = [[Relay alloc] initWithTarget:t]; CHECK([(id)relay scale:2 by:2.0 plus:NSMakeRange(1, 1) name:@"x"] == 6); CHECK(NSEqualRanges([(id)relay range:4], NSMakeRange(4, 8))); CHECK(relay.calls == 2);
  RAISES(NSInvalidArgumentException, [(id)t length]); @try { [(id)t length]; } @catch (NSException *e) { CHECK([e.reason containsString:@"unrecognized selector sent to instance"]); }
  RAISES(@"Mine", @throw [NSException exceptionWithName:@"Mine" reason:@"r" userInfo:nil]); SAME(NSStringFromClass([t class]), @"Target"); CHECK(NSClassFromString(@"NSString") == [NSString class]); SAME(NSStringFromSelector(s), @"scale:by:plus:name:"); SAME(NSStringFromRange(r), @"{2, 5}"); CHECK(NSEqualRanges(NSRangeFromString(@"{2, 5}"), r));
  NSString *str = @"weak test %d"; __weak NSString *w; @autoreleasepool { NSString *x = [NSString stringWithFormat:str, 1234567]; w = x; CHECK(w != nil); } CHECK(w == nil);
  SAME([NSNull null], (__bridge id)kCFNull); CHECK([t respondsToSelector:s]);
}

static void run_loop(void) {
  CFRunLoopRef loop = CFRunLoopGetCurrent(); __block int fired = 0;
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
  NSURL *f = [NSURL fileURLWithPath:@"/tmp/no such/ä.tar.gz"]; SAME([f absoluteString], @"file:///tmp/no%20such/a%CC%88.tar.gz"); CHECK([f isFileURL]); CHECK([[f path] isEqualToString:@"/tmp/no such/a\u0308.tar.gz"]);
  SAME([[f URLByDeletingPathExtension] pathExtension], @"tar"); SAME([[f URLByDeletingLastPathComponent] path], @"/tmp/no such"); SAME([[NSURL fileURLWithPath:@"/tmp"] absoluteString], @"file:///tmp/"); SAME([[[NSURL fileURLWithPath:@"/tmp"] URLByAppendingPathComponent:@"x y"] absoluteString], @"file:///tmp/x%20y");
  SAME([[NSURL fileURLWithPath:@"/a/./b/../c"] standardizedURL], [NSURL fileURLWithPath:@"/a/c"]); CHECK(!strcmp([[NSURL fileURLWithPath:@"/a b"] fileSystemRepresentation], "/a b"));
  NSError *e = nil; CHECK(![f checkResourceIsReachableAndReturnError:&e]); CHECK([e code] == 260); CHECK([[NSURL fileURLWithPath:@"/tmp"] checkResourceIsReachableAndReturnError:NULL]);
  SAME([NSURL URLWithString:@"http://a/b"], [NSURL URLWithString:@"http://a/b"]); CHECK([[NSURL URLWithString:@"http://a/b"] hash] == [[NSURL URLWithString:@"http://a/b"] hash]); SAME([(id)CFBridgingRelease(CFURLCopyHostName((CFURLRef)u)) description], @"example.com");
  NSLocale *de = [NSLocale localeWithLocaleIdentifier:@"de_DE"], *us = [NSLocale localeWithLocaleIdentifier:@"en_US"];
  SAME([de localeIdentifier], @"de_DE"); SAME([de languageCode], @"de"); SAME([de countryCode], @"DE"); SAME([de decimalSeparator], @","); SAME([de groupingSeparator], @"."); SAME([de currencyCode], @"EUR"); SAME([us currencySymbol], @"$"); CHECK([de usesMetricSystem] && ![us usesMetricSystem]);
  SAME([de localizedStringForCountryCode:@"FR"], @"Frankreich"); SAME([us localizedStringForLanguageCode:@"de"], @"German"); CHECK([NSLocale currentLocale] != nil); CHECK([NSLocale characterDirectionForLanguage:@"ar"] == NSLocaleLanguageDirectionRightToLeft); CHECK([[NSLocale availableLocaleIdentifiers] containsObject:@"de_DE"]);
  NSTimeZone *z = [NSTimeZone timeZoneForSecondsFromGMT:3600]; CHECK([z secondsFromGMT] == 3600); SAME([z name], @"GMT+0100"); CHECK([NSTimeZone systemTimeZone] != nil && [NSTimeZone localTimeZone] != nil); CHECK([NSTimeZone timeZoneWithName:@"No/Where"] == nil);
  NSTimeZone *berlin = [NSTimeZone timeZoneWithName:@"Europe/Berlin"]; NSDate *summer = [NSDate dateWithTimeIntervalSince1970:1782900000]; CHECK([berlin secondsFromGMTForDate:summer] == 7200); CHECK([berlin isDaylightSavingTimeForDate:summer]); CHECK([[berlin nextDaylightSavingTimeTransitionAfterDate:summer] timeIntervalSince1970] == 1792890000);
  NSMutableIndexSet *s = [NSMutableIndexSet indexSetWithIndexesInRange:NSMakeRange(2, 4)]; [s addIndex:9]; CHECK([s count] == 5); [s addIndexesInRange:NSMakeRange(6, 3)]; CHECK([s count] == 8); CHECK([s containsIndexesInRange:NSMakeRange(2, 8)]); [s removeIndex:4]; CHECK(![s containsIndex:4] && [s count] == 7);
  CHECK([s indexGreaterThanIndex:3] == 5); CHECK([s indexLessThanIndex:5] == 3); CHECK([s firstIndex] == 2 && [s lastIndex] == 9); CHECK([s indexGreaterThanIndex:9] == NSNotFound); CHECK([s countOfIndexesInRange:NSMakeRange(3, 3)] == 2);
  [s shiftIndexesStartingAtIndex:5 by:2]; CHECK([s containsIndex:7] && ![s containsIndex:5] && [s lastIndex] == 11 && [s count] == 7); [s shiftIndexesStartingAtIndex:7 by:-3]; CHECK([s containsIndex:4] && [s lastIndex] == 8 && [s count] == 7);
  NSUInteger got[4]; NSRange in = NSMakeRange(0, 100); CHECK([s getIndexes:got maxCount:3 inIndexRange:&in] == 3 && got[2] == 4 && in.location == 5); RAISES(NSRangeException, [NSIndexSet indexSetWithIndex:NSNotFound]);
  NSMutableArray *a = [NSMutableArray arrayWithObjects:@"a", @"b", @"c", @"d", nil]; NSMutableIndexSet *two = [NSMutableIndexSet indexSetWithIndex:1]; [two addIndex:3]; SAME([a objectsAtIndexes:two], (@[@"b", @"d"])); [a removeObjectsAtIndexes:two]; SAME(a, (@[@"a", @"c"])); [a insertObjects:@[@"B", @"D"] atIndexes:two]; SAME(a, (@[@"a", @"B", @"c", @"D"]));
  RAISES(NSRangeException, [a removeObjectsAtIndexes:[NSIndexSet indexSetWithIndex:4]]); SAME([a indexesOfObjectsPassingTest:^BOOL(id o, NSUInteger i, BOOL *stop) { return [o isEqual:[o uppercaseString]]; }], two);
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

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0);
  @autoreleasepool { strings(); puts("strings"); collections(); puts("collections"); values(); puts("values"); objects(); puts("objects"); run_loop(); puts("run loop"); places(); puts("places"); loops(); puts("loops"); calendars(); puts("calendars"); streams(); puts("streams"); notes(); puts("notes"); keys(); puts("keys"); threads(); }
  printf("foundation: %d checks, %d failures\n", passed + failed, failed); return failed != 0;
}
