// Small services: transformers of values, the queue of notifications, the
// centre for all programs, hosts, services in the network, Apple events and
// links in texts.
#import "../private.h"
#include "../coding.h"
#import <Foundation/NSNetwork.h>
#include <arpa/inet.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netdb.h>
#include <unistd.h>

NSString *const NSNegateBooleanTransformerName = @"NSNegateBoolean", *const NSIsNilTransformerName = @"NSIsNil", *const NSIsNotNilTransformerName = @"NSIsNotNil";
@interface MXETransformer : NSValueTransformer { @public int kind; } @end
@implementation NSValueTransformer
static NSMutableDictionary *transformers(void) {
  static NSMutableDictionary *d; static dispatch_once_t once;
  dispatch_once(&once, ^{ d = [[NSMutableDictionary alloc] init]; NSString *n[] = { NSNegateBooleanTransformerName, NSIsNilTransformerName, NSIsNotNilTransformerName }; for (int i = 0; i < 3; i++) { MXETransformer *t = [[MXETransformer alloc] init]; t->kind = i; [d setObject:t forKey:n[i]]; [t release]; } }); return d;
}
+ (void)setValueTransformer:(NSValueTransformer *)t forName:(NSString *)n { NSMutableDictionary *d = transformers(); @synchronized(d) { if (t) [d setObject:t forKey:n]; else [d removeObjectForKey:n]; } }
+ (NSValueTransformer *)valueTransformerForName:(NSString *)n {
  if (!n) return nil; NSMutableDictionary *d = transformers(); @synchronized(d) { NSValueTransformer *t = [d objectForKey:n]; if (t) return [[t retain] autorelease]; }
  // The name may be the one of a class.
  Class c = NSClassFromString(n); if (![c isSubclassOfClass:[NSValueTransformer class]]) return nil; NSValueTransformer *t = [[[c alloc] init] autorelease]; [self setValueTransformer:t forName:n]; return t;
}
+ (NSArray *)valueTransformerNames { NSMutableDictionary *d = transformers(); @synchronized(d) { return [d allKeys]; } }
+ (Class)transformedValueClass { return [NSObject class]; }
+ (BOOL)allowsReverseTransformation { return NO; }
- (id)transformedValue:(id)v { return v; }
- (id)reverseTransformedValue:(id)v { if (![[self class] allowsReverseTransformation]) _MXERaise(NSInvalidArgumentException, @"%@ does not allow reverse transformation", [self class]); return [self transformedValue:v]; }
@end
@implementation MXETransformer
+ (Class)transformedValueClass { return [NSNumber class]; }
+ (BOOL)allowsReverseTransformation { return YES; }
- (id)transformedValue:(id)v { return [NSNumber numberWithBool:kind == 0 ? ![v boolValue] : (v == nil) == (kind == 1)]; }
- (id)reverseTransformedValue:(id)v { if (kind) _MXERaise(NSInvalidArgumentException, @"This transformer has no way back"); return [self transformedValue:v]; }
@end

@implementation NSNotificationQueue
+ (NSNotificationQueue *)defaultQueue { NSMutableDictionary *d = [[NSThread currentThread] threadDictionary]; NSNotificationQueue *q = [d objectForKey:@"MXENotificationQueue"]; if (!q) { q = [[[self alloc] initWithNotificationCenter:[NSNotificationCenter defaultCenter]] autorelease]; [d setObject:q forKey:@"MXENotificationQueue"]; } return q; }
- (id)init { return [self initWithNotificationCenter:[NSNotificationCenter defaultCenter]]; }
- (id)initWithNotificationCenter:(NSNotificationCenter *)c { if ((self = [super init])) { _center = [c retain]; _waiting = [[NSMutableArray alloc] init]; } return self; }
- (void)dealloc { [_center release]; [_waiting release]; [super dealloc]; }
- (void)enqueueNotification:(NSNotification *)n postingStyle:(NSPostingStyle)s { [self enqueueNotification:n postingStyle:s coalesceMask:NSNotificationCoalescingOnName | NSNotificationCoalescingOnSender forModes:nil]; }
- (void)enqueueNotification:(NSNotification *)n postingStyle:(NSPostingStyle)s coalesceMask:(NSNotificationCoalescing)m forModes:(NSArray *)modes {
  CHECK_NIL(n); if (m) [self dequeueNotificationsMatching:n coalesceMask:m]; if (s == NSPostNow) { [_center postNotification:n]; return; }
  [_waiting addObject:n]; [self performSelector:@selector(_post:) withObject:n afterDelay:0 inModes:[modes count] ? modes : [NSArray arrayWithObject:NSDefaultRunLoopMode]];
}
- (void)_post:(NSNotification *)n { NSUInteger i = [_waiting indexOfObjectIdenticalTo:n]; if (i == NSNotFound) return; [n retain]; [_waiting removeObjectAtIndex:i]; [_center postNotification:n]; [n release]; }
- (void)dequeueNotificationsMatching:(NSNotification *)n coalesceMask:(NSUInteger)m {
  for (NSUInteger i = [_waiting count]; i-- > 0;) { NSNotification *o = [_waiting objectAtIndex:i]; if ((m & NSNotificationCoalescingOnName && ![[o name] isEqual:[n name]]) || (m & NSNotificationCoalescingOnSender && [o object] != [n object])) continue; [_waiting removeObjectAtIndex:i]; }
}
@end

// Reaches the observers in this program. Other programs are not told yet.
@implementation NSDistributedNotificationCenter
+ (NSDistributedNotificationCenter *)defaultCenter { static NSDistributedNotificationCenter *c; static dispatch_once_t once; dispatch_once(&once, ^{ c = [[self alloc] init]; }); return c; }
+ (NSDistributedNotificationCenter *)notificationCenterForType:(NSString *)t { return [self defaultCenter]; }
- (void)addObserver:(id)o selector:(SEL)s name:(NSString *)n object:(NSString *)from suspensionBehavior:(NSNotificationSuspensionBehavior)b { [self addObserver:o selector:s name:n object:from]; }
- (void)postNotificationName:(NSString *)n object:(NSString *)o userInfo:(NSDictionary *)i deliverImmediately:(BOOL)d { [self postNotificationName:n object:o userInfo:i]; }
- (BOOL)suspended { return NO; }
- (void)setSuspended:(BOOL)b {}
@end

@implementation NSHost
+ (id)currentHost {
  NSHost *h = [[[self alloc] init] autorelease]; char name[256] = "localhost"; gethostname(name, sizeof name - 1); h->_names = [[NSArray alloc] initWithObjects:[NSString stringWithUTF8String:name] ?: @"localhost", nil];
  NSMutableArray *a = [[NSMutableArray alloc] init], *own = [NSMutableArray array]; struct ifaddrs *list = NULL; char text[64];
  if (!getifaddrs(&list)) for (struct ifaddrs *i = list; i; i = i->ifa_next) { if (!i->ifa_addr) continue; int f = i->ifa_addr->sa_family; const void *p = f == AF_INET ? (void *)&((struct sockaddr_in *)i->ifa_addr)->sin_addr : (void *)&((struct sockaddr_in6 *)i->ifa_addr)->sin6_addr; if (inet_ntop(f, p, text, sizeof text)) [i->ifa_flags & IFF_LOOPBACK ? own : a addObject:[NSString stringWithUTF8String:text]]; }
  if (list) freeifaddrs(list); [a addObjectsFromArray:own]; h->_addresses = a; return h;
}
+ (id)hostWithName:(NSString *)n {
  struct addrinfo want = { .ai_socktype = SOCK_STREAM }, *list = NULL; if (!n || getaddrinfo([n UTF8String], NULL, &want, &list)) return nil; NSHost *h = [[[self alloc] init] autorelease]; h->_names = [[NSArray alloc] initWithObjects:n, nil]; NSMutableArray *a = [[NSMutableArray alloc] init]; char text[64];
  for (struct addrinfo *i = list; i; i = i->ai_next) if (!getnameinfo(i->ai_addr, i->ai_addrlen, text, sizeof text, NULL, 0, NI_NUMERICHOST)) [a addObject:[NSString stringWithUTF8String:text]]; freeaddrinfo(list); h->_addresses = a; return h;
}
- (void)dealloc { [_names release]; [_addresses release]; [super dealloc]; }
- (NSString *)name { return [_names firstObject]; }
- (NSString *)localizedName { return [_names firstObject]; }
- (NSString *)address { return [_addresses firstObject]; }
- (NSArray *)names { return _names; }
- (NSArray *)addresses { return _addresses; }
@end

NSString *const NSNetServicesErrorCode = @"NSNetServicesErrorCode", *const NSNetServicesErrorDomain = @"NSNetServicesErrorDomain";
// There is no service that makes names known in the network. Programs get the
// answer that is meant for this.
@implementation NSNetService
- (id)initWithDomain:(NSString *)d type:(NSString *)t name:(NSString *)n port:(int)p { if ((self = [super init])) { _domain = [d copy]; _type = [t copy]; _name = [n copy]; _port = p; } return self; }
- (void)dealloc { [NSObject cancelPreviousPerformRequestsWithTarget:self]; [_domain release]; [_type release]; [_name release]; [super dealloc]; }
@synthesize name = _name, type = _type, domain = _domain, port = _port, delegate = _delegate;
- (void)_fail:(NSNumber *)publish { NSDictionary *e = [NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:-72000], NSNetServicesErrorCode, [NSNumber numberWithInt:10], NSNetServicesErrorDomain, nil];
  if ([publish boolValue]) { if ([_delegate respondsToSelector:@selector(netService:didNotPublish:)]) [_delegate netService:self didNotPublish:e]; } else if ([_delegate respondsToSelector:@selector(netService:didNotResolve:)]) [_delegate netService:self didNotResolve:e]; }
- (void)publish { [self performSelector:@selector(_fail:) withObject:[NSNumber numberWithBool:YES] afterDelay:0]; }
- (void)resolveWithTimeout:(NSTimeInterval)t { [self performSelector:@selector(_fail:) withObject:[NSNumber numberWithBool:NO] afterDelay:0]; }
- (void)stop { [NSObject cancelPreviousPerformRequestsWithTarget:self]; if ([_delegate respondsToSelector:@selector(netServiceDidStop:)]) [_delegate netServiceDidStop:self]; }
@end

@implementation NSAppleEventDescriptor
+ (NSAppleEventDescriptor *)descriptorWithString:(NSString *)s { NSAppleEventDescriptor *d = [[[self alloc] init] autorelease]; d->_text = [s copy]; return d; }
- (void)dealloc { [_text release]; [_parts release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSAppleEventDescriptor *d = [[[self class] alloc] init]; d->_text = [_text copy]; d->_parts = [_parts mutableCopy]; return d; }
- (NSString *)stringValue { return _text; }
- (NSAppleEventDescriptor *)descriptorAtIndex:(NSInteger)i { return i == 1 ? self : nil; } - (NSInteger)numberOfItems { return _text ? 1 : 0; } - (unsigned)descriptorType { return 0x75747874; /* utxt */ }
- (NSAppleEventDescriptor *)paramDescriptorForKeyword:(AEKeyword)k { return [_parts objectForKey:[NSNumber numberWithUnsignedInt:k]]; }
- (void)setParamDescriptor:(NSAppleEventDescriptor *)d forKeyword:(AEKeyword)k { if (!_parts) _parts = [[NSMutableDictionary alloc] init]; [_parts setObject:d forKey:[NSNumber numberWithUnsignedInt:k]]; }
@end
@interface MXEEventHandler : NSObject { @public id object; SEL action; } @end
@implementation MXEEventHandler @end
@implementation NSAppleEventManager
+ (NSAppleEventManager *)sharedAppleEventManager { static NSAppleEventManager *m; static dispatch_once_t once; dispatch_once(&once, ^{ m = [[self alloc] init]; }); return m; }
- (id)init { if ((self = [super init])) _handlers = [[NSMutableDictionary alloc] init]; return self; }
static NSNumber *both(AEEventClass c, AEEventID i) { return [NSNumber numberWithUnsignedLongLong:(uint64_t)c << 32 | i]; }
- (void)setEventHandler:(id)o andSelector:(SEL)s forEventClass:(AEEventClass)c andEventID:(AEEventID)i { MXEEventHandler *h = [[MXEEventHandler alloc] init]; h->object = o; h->action = s; [_handlers setObject:h forKey:both(c, i)]; [h release]; }
- (void)removeEventHandlerForEventClass:(AEEventClass)c andEventID:(AEEventID)i { [_handlers removeObjectForKey:both(c, i)]; }
- (NSAppleEventDescriptor *)currentAppleEvent { return nil; }
- (NSAppleEventDescriptor *)currentReplyAppleEvent { return nil; }
// AppKit hands over an address that the program was started with.
- (BOOL)_open:(NSString *)address {
  MXEEventHandler *h = [_handlers objectForKey:both('GURL', 'GURL')]; if (!h) return NO; NSAppleEventDescriptor *e = [[[NSAppleEventDescriptor alloc] init] autorelease], *r = [[[NSAppleEventDescriptor alloc] init] autorelease];
  [e setParamDescriptor:[NSAppleEventDescriptor descriptorWithString:address] forKeyword:'----']; [h->object performSelector:h->action withObject:e withObject:r]; return YES;
}
@end

@interface MXEWebLink : NSTextCheckingResult { @public NSURL *url; NSRange range; } @end
@implementation MXEWebLink
- (void)dealloc { [url release]; [super dealloc]; }
- (NSTextCheckingType)resultType { return NSTextCheckingTypeLink; }
- (NSRange)range { return range; }
- (NSUInteger)numberOfRanges { return 1; }
- (NSRange)rangeAtIndex:(NSUInteger)i { if (i) OUT_OF_RANGE(i, 1); return range; }
- (NSURL *)URL { return url; }
- (NSTextCheckingResult *)resultByAdjustingRangesWithOffset:(NSInteger)o { MXEWebLink *l = [[[MXEWebLink alloc] init] autorelease]; l->url = [url retain]; l->range = NSMakeRange(range.location + (NSUInteger)o, range.length); return l; }
@end
@implementation NSTextCheckingResult (NSLinks)
- (NSURL *)URL { return nil; }
@end
@implementation NSDataDetector
+ (NSDataDetector *)dataDetectorWithTypes:(uint64_t)t error:(NSError **)e { return [[[self alloc] initWithTypes:t error:e] autorelease]; }
// Finds links. Other kinds, such as dates, are never found.
- (id)initWithTypes:(uint64_t)t error:(NSError **)e {
  self = [super initWithPattern:@"\\b(?:(?:https?|ftp)://|magnet:\\?|mailto:|www\\.)[^\\s<>\"]+|\\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)+" options:NSRegularExpressionCaseInsensitive error:e]; if (self) _kinds = t; return self;
}
- (uint64_t)checkingTypes { return _kinds; }
- (void)enumerateMatchesInString:(NSString *)s options:(NSMatchingOptions)o range:(NSRange)r usingBlock:(void (^)(NSTextCheckingResult *, NSMatchingFlags, BOOL *))b {
  if (!(_kinds & NSTextCheckingTypeLink)) return;
  [super enumerateMatchesInString:s options:o range:r usingBlock:^(NSTextCheckingResult *m, NSMatchingFlags f, BOOL *stop) {
    if (!m) { b(m, f, stop); return; } NSRange at = [m range]; NSUInteger open = 0, shut = 0; for (NSUInteger i = at.location; i < NSMaxRange(at); i++) { unichar c = [s characterAtIndex:i]; open += c == '('; shut += c == ')'; }
    // Punctuation at the end belongs to the sentence.
    while (at.length) { unichar c = [s characterAtIndex:NSMaxRange(at) - 1]; if (c == ')' && shut > open) shut--; else if (!strchr(".,;:!?'", c < 128 ? (int)c : 'a')) break; at.length--; }
    NSString *text = [s substringWithRange:at], *low = [text lowercaseString]; if ([low hasPrefix:@"www."]) text = [@"http://" stringByAppendingString:text]; else if ([low rangeOfString:@":"].location == NSNotFound) text = [@"mailto:" stringByAppendingString:text];
    NSURL *u = [NSURL URLWithString:text]; if (!u) return; MXEWebLink *l = [[[MXEWebLink alloc] init] autorelease]; l->url = [u retain]; l->range = at; b(l, f, stop);
  }];
}
@end

// Comparisons that scripts use.
@implementation NSObject (NSComparisonMethods)
- (BOOL)isEqualTo:(id)o { return self == o || [self isEqual:o]; } - (BOOL)isNotEqualTo:(id)o { return ![self isEqualTo:o]; }
static NSComparisonResult order(id a, id b) { return [a respondsToSelector:@selector(compare:)] ? [a compare:b] : NSOrderedSame; }
- (BOOL)isLessThan:(id)o { return order(self, o) == NSOrderedAscending; } - (BOOL)isGreaterThan:(id)o { return order(self, o) == NSOrderedDescending; } - (BOOL)isLessThanOrEqualTo:(id)o { return order(self, o) != NSOrderedDescending; } - (BOOL)isGreaterThanOrEqualTo:(id)o { return order(self, o) != NSOrderedAscending; }
@end
NSString *NSFileTypeForHFSTypeCode(unsigned c) { char t[7] = {'\'', (char)(c >> 24), (char)(c >> 16), (char)(c >> 8), (char)c, '\''}; return [NSString stringWithUTF8String:t]; }
unsigned NSHFSTypeCodeFromFileType(NSString *s) { const char *t = [s UTF8String]; return t && strlen(t) == 6 && t[0] == '\'' && t[5] == '\'' ? (unsigned)(unsigned char)t[1] << 24 | (unsigned)(unsigned char)t[2] << 16 | (unsigned)(unsigned char)t[3] << 8 | (unsigned char)t[4] : 0; }

// Which encoding a text probably has: marks at the beginning, then UTF-8, then Western Europe.
NSString *const NSStringEncodingDetectionSuggestedEncodingsKey = @"NSStringEncodingDetectionSuggestedEncodingsKey", *const NSStringEncodingDetectionDisallowedEncodingsKey = @"NSStringEncodingDetectionDisallowedEncodingsKey", *const NSStringEncodingDetectionUseOnlySuggestedEncodingsKey = @"NSStringEncodingDetectionUseOnlySuggestedEncodingsKey", *const NSStringEncodingDetectionAllowLossyKey = @"NSStringEncodingDetectionAllowLossyKey", *const NSStringEncodingDetectionFromWindowsKey = @"NSStringEncodingDetectionFromWindowsKey", *const NSStringEncodingDetectionLossySubstitutionKey = @"NSStringEncodingDetectionLossySubstitutionKey", *const NSStringEncodingDetectionLikelyLanguageKey = @"NSStringEncodingDetectionLikelyLanguageKey";
@implementation NSString (NSStringEncodingDetection)
+ (NSStringEncoding)stringEncodingForData:(NSData *)d encodingOptions:(NSDictionary *)o convertedString:(NSString **)out usedLossyConversion:(BOOL *)lossy {
  if (lossy) *lossy = NO; const unsigned char *b = [d bytes]; NSUInteger n = [d length]; NSMutableArray *a = [NSMutableArray array]; if (n > 1 && ((b[0] == 0xff && b[1] == 0xfe) || (b[0] == 0xfe && b[1] == 0xff))) [a addObject:[NSNumber numberWithUnsignedInteger:NSUnicodeStringEncoding]]; [a addObject:[NSNumber numberWithUnsignedInteger:NSUTF8StringEncoding]]; id more = [o objectForKey:NSStringEncodingDetectionSuggestedEncodingsKey]; if (more) [a addObjectsFromArray:more]; [a addObject:[NSNumber numberWithUnsignedInteger:NSWindowsCP1252StringEncoding]]; [a addObject:[NSNumber numberWithUnsignedInteger:NSISOLatin1StringEncoding]];
  for (NSNumber *e in a) { NSString *s = [[[NSString alloc] initWithData:d encoding:[e unsignedIntegerValue]] autorelease]; if (s) { if (out) *out = s; return [e unsignedIntegerValue]; } } if (out) *out = nil; return 0;
}
@end

// There is no index of the files for programs to search, so a search does not start.
NSString *const NSMetadataQueryLocalComputerScope = @"kMDQueryScopeComputer", *const NSMetadataQueryUserHomeScope = @"kMDQueryScopeHome", *const NSMetadataQueryDidUpdateNotification = @"NSMetadataQueryDidUpdateNotification", *const NSMetadataQueryDidFinishGatheringNotification = @"NSMetadataQueryDidFinishGatheringNotification";
@interface NSMetadataQuery : NSObject @property (copy) NSPredicate *predicate; @property (copy) NSArray *searchScopes, *searchItems, *sortDescriptors, *valueListAttributes, *groupingAttributes; @property (assign) id delegate; @property NSTimeInterval notificationBatchingInterval; @end
@implementation NSMetadataQuery
- (void)dealloc { [_predicate release]; [_searchScopes release]; [_searchItems release]; [_sortDescriptors release]; [_valueListAttributes release]; [_groupingAttributes release]; [super dealloc]; }
- (BOOL)startQuery { return NO; } - (void)stopQuery { } - (BOOL)isStarted { return NO; } - (BOOL)isGathering { return NO; } - (BOOL)isStopped { return YES; } - (void)disableUpdates { } - (void)enableUpdates { }
- (NSUInteger)resultCount { return 0; } - (NSArray *)results { return [NSArray array]; } - (id)resultAtIndex:(NSUInteger)i { [NSException raise:NSRangeException format:@"the search has no results"]; return nil; }
@end
