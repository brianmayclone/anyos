// Messages between two programs: this one starts itself again as the server.
#import <Foundation/Foundation.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #x); } } while (0)
typedef struct { double x; int n; } Pair;
@protocol Client
- (NSString *)nameWith:(in bycopy NSString *)s;
- (oneway void)note:(in bycopy NSArray *)a;
@end
@protocol Server
- (int)add:(int)a to:(double)b;
- (Pair)turn:(Pair)p;
- (bycopy NSArray *)listOf:(in bycopy NSDictionary *)d;
- (unsigned long)connect:(byref in id<Client>)c pid:(int)p;
- (NSString *)askClient:(in bycopy NSString *)s;
- (BOOL)parts:(in bycopy NSString *)s first:(out bycopy NSString **)f count:(inout int *)n;
- (byref NSMutableArray *)shelf;
- (oneway void)send:(int)n;
- (void)fail;
- (void)sleep:(double)t;
- (const char *)letters:(const char *)s;
- (oneway void)quit;
@end
@interface Server : NSObject <Server> { @public id client; NSMutableArray *shelf; int sent, dead; } - (void)hidden; @end
@implementation Server
- (int)add:(int)a to:(double)b { return a + (int)b; }
- (Pair)turn:(Pair)p { return (Pair){p.n, (int)p.x}; }
- (NSArray *)listOf:(NSDictionary *)d { return [d.allKeys sortedArrayUsingSelector:@selector(compare:)]; }
- (unsigned long)connect:(id)c pid:(int)p {
  [(NSDistantObject *)c setProtocolForProxy:@protocol(Client)]; client = c;
  [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(died:) name:NSConnectionDidDieNotification object:[c connectionForProxy]]; return (unsigned long)p * 2;
}
- (void)died:(NSNotification *)n { dead++; exit(client && dead == 1 ? 7 : 8); }
- (NSString *)askClient:(NSString *)s { return [@"<" stringByAppendingString:[client nameWith:s]]; }
- (BOOL)parts:(NSString *)s first:(NSString **)f count:(int *)n { NSArray *a = [s componentsSeparatedByString:@" "]; if (f) *f = a[0]; *n += (int)a.count; return YES; }
- (NSMutableArray *)shelf { if (!shelf) shelf = [NSMutableArray new]; return shelf; }
- (void)send:(int)n { sent += n; [client note:@[@(sent), [NSData dataWithBytes:"ab" length:2]]]; }
- (void)fail { [NSException raise:@"Trouble" format:@"number %d", 5]; }
- (void)sleep:(double)t { [NSThread sleepForTimeInterval:t]; }
- (const char *)letters:(const char *)s { return [[NSString stringWithUTF8String:s] uppercaseString].UTF8String; }
- (void)quit { exit(3); }
- (void)hidden { puts("FAIL hidden"); }
@end
@interface Client : NSObject <Client> { @public NSMutableArray *notes; int died; } @end
@implementation Client
- (NSString *)nameWith:(NSString *)s { return [s stringByAppendingString:@"!"]; }
- (void)note:(NSArray *)a { if (!notes) notes = [NSMutableArray new]; [notes addObject:a]; }
- (void)died:(NSNotification *)n { died++; }
@end
@protocol Wrong
- (int)add:(NSString *)a to:(double)b;
- (void)hidden;
@end
static NSString *raised(void (^b)(void)) { @try { b(); } @catch (NSException *e) { return e.name; } return nil; }

int main(int argc, char **argv) { @autoreleasepool {
  setvbuf(stdout, NULL, _IOLBF, 0); NSString *name = argc > 2 ? @(argv[2]) : [NSString stringWithFormat:@"/Applications/Test.app-%d", getpid()];
  if (argc > 2) {
    Server *s = [Server new]; NSConnection *c = [[NSConnection alloc] initWithReceivePort:[NSPort port] sendPort:nil]; c.rootObject = [NSProtocolChecker protocolCheckerWithTarget:s protocol:@protocol(Server)]; c.requestTimeout = 5; c.replyTimeout = 5;
    if (![c registerName:name]) return 9; if ([[NSConnection new] registerName:name]) return 10;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:30]]; return 11;
  }
  CHECK([NSConnection connectionWithRegisteredName:name host:nil] == nil);
  NSTask *t = [NSTask new]; t.launchPath = NSProcessInfo.processInfo.arguments[0]; t.arguments = @[@"server", name]; [t launch]; NSConnection *c = nil;
  for (int i = 0; i < 100 && !c; i++) { c = [NSConnection connectionWithRegisteredName:name host:nil]; if (!c) [NSThread sleepForTimeInterval:.05]; }
  CHECK(c && c.valid); if (!c) return 1; id<Server> s = (id)c.rootProxy; [(NSDistantObject *)s setProtocolForProxy:@protocol(Server)]; CHECK([(id)s connectionForProxy] == c && (id)c.rootProxy == (id)s);
  Client *me = [Client new]; [NSNotificationCenter.defaultCenter addObserver:me selector:@selector(died:) name:NSConnectionDidDieNotification object:c];
  CHECK([s add:3 to:4.5] == 7); Pair p = [s turn:(Pair){2.5, 9}]; CHECK(p.x == 9 && p.n == 2); CHECK(([[s listOf:@{@"b": @1, @"a": NSNull.null}] isEqual:@[@"a", @"b"]]));
  CHECK([s connect:me pid:21] == 42); CHECK([[s askClient:@"Me"] isEqual:@"<Me!"]);
  NSString *f = nil; int n = 10; CHECK([s parts:@"one two three" first:&f count:&n] && [f isEqual:@"one"] && n == 13); CHECK([s parts:@"x" first:NULL count:&n] && n == 14);
  NSMutableArray *a = [s shelf]; [a addObject:@"kept"]; CHECK(a.isProxy && a.count == 1 && [a[0] isEqual:@"kept"]); CHECK([s shelf] == a && [[s shelf] count] == 1); a = nil;
  for (int i = 0; i < 200; i++) [s send:1]; NSDate *end = [NSDate dateWithTimeIntervalSinceNow:5]; while (me->notes.count < 200 && end.timeIntervalSinceNow > 0) [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode beforeDate:end];
  CHECK(me->notes.count == 200 && [me->notes[199][0] intValue] == 200 && [me->notes[0][1] length] == 2); CHECK(!strcmp([s letters:"abc"], "ABC"));
  CHECK([raised(^{ [s fail]; }) isEqual:@"Trouble"]); CHECK([s add:1 to:1] == 2);
  id<Wrong> w = (id)[NSConnection connectionWithRegisteredName:name host:nil].rootProxy; [(NSDistantObject *)w setProtocolForProxy:@protocol(Wrong)]; CHECK([raised(^{ [w add:@"x" to:1]; }) isEqual:NSInvalidArgumentException]); CHECK([raised(^{ [w hidden]; }) isEqual:NSInvalidArgumentException]);
  NSData *big = [NSMutableData dataWithLength:3000000]; CHECK([[s listOf:@{@"k": big}] count] == 1);
  __block int other = 0; NSThread *h = [[NSThread alloc] initWithBlock:^{ other = [s add:20 to:22]; }]; [h start]; while (!h.finished) [NSThread sleepForTimeInterval:.01]; CHECK(other == 42);
  c.replyTimeout = .3; CHECK([raised(^{ [s sleep:1]; }) isEqual:NSPortTimeoutException]); c.replyTimeout = 5; CHECK([s add:2 to:2] == 4);
  CHECK(me->died == 0); [c invalidate]; CHECK(me->died == 1 && !c.valid); CHECK(raised(^{ [s add:1 to:1]; }) != nil); [t waitUntilExit]; CHECK(t.terminationStatus == 7);
  // The name of a program that ended is free again.
  NSConnection *d = [NSConnection serviceConnectionWithName:name rootObject:me]; CHECK(d.valid); [d invalidate]; CHECK([NSConnection connectionWithRegisteredName:name host:nil] == nil);
  t = [NSTask new]; t.launchPath = NSProcessInfo.processInfo.arguments[0]; t.arguments = @[@"server", name]; [t launch]; c = nil; for (int i = 0; i < 100 && !c; i++) { c = [NSConnection connectionWithRegisteredName:name host:nil]; if (!c) [NSThread sleepForTimeInterval:.05]; }
  [NSNotificationCenter.defaultCenter addObserver:me selector:@selector(died:) name:NSConnectionDidDieNotification object:c]; s = (id)c.rootProxy; CHECK([s add:5 to:5] == 10); [s quit]; end = [NSDate dateWithTimeIntervalSinceNow:5]; while (me->died < 2 && end.timeIntervalSinceNow > 0) [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode beforeDate:end]; CHECK(me->died == 2 && !c.valid);
  printf("remote: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
