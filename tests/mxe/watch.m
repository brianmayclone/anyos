// Streams of changes in folders.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

typedef struct Stream Stream;
typedef struct { CFIndex version; void *x; const void *(*retain)(const void *); void (*release)(const void *); CFStringRef (*describe)(const void *); } Context;
typedef void (*Told)(const Stream *, void *, size_t, void *, const uint32_t *, const uint64_t *);
extern Stream *FSEventStreamCreate(CFAllocatorRef, Told, const Context *, CFArrayRef, uint64_t, double, uint32_t);
extern Stream *FSEventStreamCreateRelativeToDevice(CFAllocatorRef, Told, const Context *, dev_t, CFArrayRef, uint64_t, double, uint32_t);
extern void FSEventStreamSetDispatchQueue(Stream *, dispatch_queue_t), FSEventStreamScheduleWithRunLoop(Stream *, CFRunLoopRef, CFStringRef), FSEventStreamStop(Stream *);
extern void FSEventStreamInvalidate(Stream *), FSEventStreamRelease(Stream *), FSEventStreamFlushSync(Stream *);
extern Boolean FSEventStreamStart(Stream *);
extern uint64_t FSEventsGetCurrentEventId(void), FSEventStreamGetLatestEventId(const Stream *);
enum { SINCE_FILES = 0x10, CF_TYPES = 1, WATCH_ROOT = 4 };
static const uint64_t NOW = UINT64_MAX;

@interface Log : NSObject { @public NSMutableDictionary *seen; uint64_t last; BOOL ordered; int calls; } @end
@implementation Log
- (id)init { if ((self = [super init])) { seen = [NSMutableDictionary dictionary]; ordered = YES; } return self; }
- (void)path:(NSString *)p flags:(uint32_t)f number:(uint64_t)n { @synchronized (self) { seen[p] = @([seen[p] unsignedIntValue] | f); if (n <= last) ordered = NO; last = n; } }
- (uint32_t)of:(NSString *)p { @synchronized (self) { return [seen[p] unsignedIntValue]; } }
- (BOOL)has:(NSString *)p { @synchronized (self) { return seen[p] != nil; } }
@end
static void words(const Stream *s, void *x, size_t n, void *paths, const uint32_t *f, const uint64_t *numbers) {
    Log *l = (__bridge Log *)x; l->calls++;
    for (size_t i = 0; i < n; i++) [l path:@(((char **)paths)[i]) flags:f[i] number:numbers[i]];
}
static void objects(const Stream *s, void *x, size_t n, void *paths, const uint32_t *f, const uint64_t *numbers) {
    NSArray *a = (__bridge NSArray *)paths; Log *l = (__bridge Log *)x; l->calls++;
    for (size_t i = 0; i < n; i++) [l path:a[i] flags:f[i] number:numbers[i]];
}
static BOOL soon(BOOL (^there)(void)) { for (int i = 0; i < 300; i++) { if (there()) return YES; [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]]; } return NO; }
static NSString *at(NSString *d, NSString *n) { return [d stringByAppendingPathComponent:n]; }
static void put(NSString *p, NSString *t) { [t writeToFile:p atomically:NO encoding:NSUTF8StringEncoding error:NULL]; }

// Each file, on a queue.
static void files(NSString *d) {
    Log *l = [Log new]; Context c = {0, (__bridge void *)l};
    Stream *s = FSEventStreamCreate(NULL, objects, &c, (__bridge CFArrayRef)@[d], NOW, .05, SINCE_FILES | CF_TYPES | WATCH_ROOT);
    FSEventStreamSetDispatchQueue(s, dispatch_queue_create("told", NULL)); CHECK(FSEventStreamStart(s));
    NSString *a = at(d, @"a"), *b = at(d, @"b"), *deep = at(d, @"old/deep"), *made = at(d, @"new"), *inner = at(made, @"inner");
    put(a, @"one"); CHECK(soon(^{ return (BOOL)(([l of:a] & 0x11100) == 0x11100); }));
    put(deep, @"x"); CHECK(soon(^{ return [l has:deep]; }));
    rename(a.fileSystemRepresentation, b.fileSystemRepresentation); CHECK(soon(^{ return (BOOL)([l of:a] & 0x800 && [l of:b] & 0x800); }));
    mkdir(made.fileSystemRepresentation, 0755); put(inner, @"early"); CHECK(soon(^{ return (BOOL)(([l of:made] & 0x20100) == 0x20100 && [l has:inner]); }));
    [NSThread sleepForTimeInterval:.2]; NSString *late = at(made, @"late"); put(late, @"x"); CHECK(soon(^{ return [l has:late]; }));
    unlink(b.fileSystemRepresentation); CHECK(soon(^{ return (BOOL)(([l of:b] & 0x200) != 0); }));
    NSString *moved = at(d, @"moved"), *after = at(moved, @"after"); rename(made.fileSystemRepresentation, moved.fileSystemRepresentation); [NSThread sleepForTimeInterval:.2];
    put(after, @"x"); CHECK(soon(^{ return [l has:after]; }));
    CHECK(l->ordered && FSEventStreamGetLatestEventId(s) == l->last);
    FSEventStreamStop(s); int calls = l->calls; put(at(d, @"unseen"), @"x"); [NSThread sleepForTimeInterval:.2]; CHECK(l->calls == calls && ![l has:at(d, @"unseen")]);
    FSEventStreamInvalidate(s); FSEventStreamRelease(s);
}
// Only the folders, on a run loop, and what is lost.
static void folders(NSString *d) {
    Log *l = [Log new]; Context c = {0, (__bridge void *)l};
    Stream *s = FSEventStreamCreate(NULL, words, &c, (__bridge CFArrayRef)@[d], NOW, .05, 0);
    FSEventStreamScheduleWithRunLoop(s, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode); CHECK(FSEventStreamStart(s));
    NSString *old = [at(d, @"old") stringByAppendingString:@"/"], *top = [d stringByAppendingString:@"/"];
    put(at(d, @"old/more"), @"x"); CHECK(soon(^{ return [l has:old]; })); CHECK(![l has:top] && [l of:old] == 0);
    put(at(d, @"c"), @"x"); FSEventStreamFlushSync(s); CHECK([l has:top]);
    FSEventStreamStop(s); FSEventStreamInvalidate(s); FSEventStreamRelease(s);
    uint64_t before = FSEventsGetCurrentEventId(); CHECK(FSEventsGetCurrentEventId() > before);
    struct stat st; stat(d.fileSystemRepresentation, &st); l = [Log new]; c.x = (__bridge void *)l;
    s = FSEventStreamCreateRelativeToDevice(NULL, words, &c, st.st_dev, (__bridge CFArrayRef)@[[d substringFromIndex:1]], before, .01, 0);
    FSEventStreamScheduleWithRunLoop(s, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode); CHECK(s && FSEventStreamStart(s));
    CHECK(soon(^{ return (BOOL)(([l of:[top substringFromIndex:1]] & 0x11) == 0x11); }));
    FSEventStreamStop(s); FSEventStreamInvalidate(s); FSEventStreamRelease(s);
}
int main(void) { @autoreleasepool {
    NSString *d = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"watch-%d", getpid()]];
    [[NSFileManager defaultManager] createDirectoryAtPath:at(d, @"old") withIntermediateDirectories:YES attributes:nil error:NULL];
    files(d); folders(d); [[NSFileManager defaultManager] removeItemAtPath:d error:NULL];
    printf("watch: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
