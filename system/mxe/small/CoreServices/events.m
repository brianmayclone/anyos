// Streams of changes in folders (FSEvents), from the watches of the kernel. A
// watch is for one folder, so a stream has one for each folder of the tree.
#import <Foundation/Foundation.h>
#include <dirent.h>
#include <dispatch/dispatch.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

/// The host gives a descriptor to read and numbers for the folders.
extern int mxe_watch_open(void), mxe_watch_add(int fd, const char *folder), mxe_watch_remove(int fd, int number);
typedef struct { int number; uint32_t what, pair, length; char name[]; } Change;
enum { MODIFIED = 2, ATTRIBUTES = 4, MOVED_FROM = 0x40, MOVED_TO = 0x80, CREATED = 0x100, REMOVED = 0x200, SELF_GONE = 0x400, SELF_MOVED = 0x800, LOST = 0x4000, NO_WATCH = 0x8000, FOLDER = 0x40000000 };

typedef uint32_t Flags;
enum : Flags { CF_TYPES = 1, NO_DEFER = 2, WATCH_ROOT = 4, FILES = 0x10, EXTENDED = 0x40 }; // of a stream
enum : Flags { SCAN = 1, HISTORY_DONE = 0x10, ROOT_CHANGED = 0x20, IS_CREATED = 0x100, IS_REMOVED = 0x200, IS_META = 0x400, IS_RENAMED = 0x800, IS_MODIFIED = 0x1000, IS_FILE = 0x10000, IS_FOLDER = 0x20000, IS_LINK = 0x40000 }; // of an event
enum { MOST_FOLDERS = 8192 };
static const uint64_t SINCE_NOW = UINT64_MAX;

typedef struct Stream Stream;
typedef void (*Told)(const Stream *, void *x, size_t n, void *paths, const Flags *flags, const uint64_t *numbers);
typedef struct { CFIndex version; void *x; const void *(*retain)(const void *); void (*release)(const void *); CFStringRef (*describe)(const void *); } Context;
struct Stream {
    _Atomic int references;
    Told told;
    Context context;
    NSArray *roots;
    uint64_t since;
    double latency;
    Flags flags;
    bool relative; // paths without the slash of the device
    bool running, due;
    int watch;
    NSMutableDictionary *folders; // number: path
    NSMutableArray *order;        // paths of events, each once
    NSMutableDictionary *events;  // path: flags
    dispatch_queue_t own;         // guards all of the above
    dispatch_source_t source;
    dispatch_queue_t queue;
    CFRunLoopRef loop;
    CFStringRef mode;
    _Atomic uint64_t last;
};

void FSEventStreamRetain(Stream *s), FSEventStreamRelease(Stream *s);

// Numbers of events grow, also from one start of the computer to the next.
uint64_t FSEventsGetCurrentEventId(void) {
    static _Atomic uint64_t newest;
    struct timeval t;
    gettimeofday(&t, NULL);
    uint64_t now = (uint64_t)t.tv_sec * 1000000 + (uint64_t)t.tv_usec, old = newest;
    do if (old >= now) now = old + 1; while (!__c11_atomic_compare_exchange_strong(&newest, &old, now, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST));
    return now;
}

// ---- Telling the program
static void deliver(Stream *s, NSArray *paths, NSArray *kinds) {
    const size_t n = [paths count];
    Flags *flags = calloc(n, sizeof *flags);
    uint64_t *numbers = calloc(n, sizeof *numbers);
    const char **plain = calloc(n, sizeof *plain);
    NSMutableArray *shown = [NSMutableArray array];
    for (size_t i = 0; i < n; i++) {
        NSString *path = [paths objectAtIndex:i];
        if (s->relative && [path hasPrefix:@"/"]) path = [path substringFromIndex:1];
        flags[i] = [[kinds objectAtIndex:i] unsignedIntValue];
        numbers[i] = FSEventsGetCurrentEventId();
        plain[i] = [path fileSystemRepresentation];
        [shown addObject:s->flags & EXTENDED ? (id)[NSDictionary dictionaryWithObject:path forKey:@"path"] : path];
    }
    s->last = numbers[n - 1];
    if (s->running) s->told(s, s->context.x, n, s->flags & CF_TYPES ? (void *)shown : (void *)plain, flags, numbers);
    free(flags); free(numbers); free(plain);
}
// On the own queue. With `here` the caller tells the program.
static void (^gathered(Stream *s))(void) {
    s->due = false;
    if (![s->order count]) return nil;
    NSArray *paths = [[s->order copy] autorelease], *kinds = [s->events objectsForKeys:paths notFoundMarker:[NSNumber numberWithInt:0]];
    [s->order removeAllObjects];
    [s->events removeAllObjects];
    FSEventStreamRetain(s);
    return [[^{ @autoreleasepool { deliver(s, paths, kinds); FSEventStreamRelease(s); } } copy] autorelease];
}
static void tell(Stream *s) {
    void (^work)(void) = gathered(s);
    if (!work) return;
    if (s->queue) dispatch_async(s->queue, work);
    else if (s->loop) { CFRunLoopPerformBlock(s->loop, s->mode, work); CFRunLoopWakeUp(s->loop); }
    else FSEventStreamRelease(s); // nobody listens
}
static void note(Stream *s, NSString *path, Flags f) {
    if (!(s->flags & FILES)) {
        if (![path hasSuffix:@"/"]) path = [path stringByAppendingString:@"/"];
        f &= SCAN | HISTORY_DONE | ROOT_CHANGED;
    }
    NSNumber *old = [s->events objectForKey:path];
    if (!old) [s->order addObject:path];
    [s->events setObject:[NSNumber numberWithUnsignedInt:[old unsignedIntValue] | f] forKey:path];
    if (s->due) return;
    s->due = true;
    FSEventStreamRetain(s);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(fmax(0, s->latency) * NSEC_PER_SEC)), s->own, ^{ if (s->due) tell(s); FSEventStreamRelease(s); });
}

// ---- Watching
static NSString *below(NSString *folder, const char *name) {
    return [folder stringByAppendingPathComponent:[[NSFileManager defaultManager] stringWithFileSystemRepresentation:name length:strlen(name)]];
}
// Watches the folder and those in it. What is in a new folder may be older than
// its watch, so `fresh` tells about it.
static void watch(Stream *s, NSString *path, bool fresh) {
    if ([s->folders count] >= MOST_FOLDERS) return;
    const int number = mxe_watch_add(s->watch, [path fileSystemRepresentation]);
    if (number < 0) return;
    [s->folders setObject:path forKey:[NSNumber numberWithInt:number]];
    DIR *d = opendir([path fileSystemRepresentation]);
    if (!d) return;
    for (struct dirent *e; (e = readdir(d));) @autoreleasepool {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        NSString *inner = below(path, e->d_name);
        bool folder = e->d_type == DT_DIR;
        if (e->d_type == DT_UNKNOWN) { struct stat st; folder = !lstat([inner fileSystemRepresentation], &st) && S_ISDIR(st.st_mode); }
        if (fresh) note(s, s->flags & FILES ? inner : path, IS_CREATED | (folder ? IS_FOLDER : e->d_type == DT_LNK ? IS_LINK : IS_FILE));
        if (folder) watch(s, inner, fresh);
    }
    closedir(d);
}
static void forget(Stream *s, NSString *path) {
    NSString *inside = [path stringByAppendingString:@"/"];
    for (NSNumber *n in [s->folders allKeys]) {
        NSString *p = [s->folders objectForKey:n];
        if (![p isEqual:path] && ![p hasPrefix:inside]) continue;
        mxe_watch_remove(s->watch, [n intValue]);
        [s->folders removeObjectForKey:n];
    }
}
static void changed(Stream *s, const Change *c) {
    if (c->what & LOST) { for (NSString *r in s->roots) note(s, r, SCAN); return; }
    NSNumber *number = [NSNumber numberWithInt:c->number];
    NSString *folder = [s->folders objectForKey:number];
    if (!folder) return;
    if (c->what & NO_WATCH) { [s->folders removeObjectForKey:number]; return; }
    if (!c->length || !c->name[0]) {
        const bool root = [s->roots containsObject:folder];
        if (c->what & (SELF_GONE | SELF_MOVED) && root && s->flags & WATCH_ROOT) note(s, folder, ROOT_CHANGED);
        else if (c->what & ATTRIBUTES) note(s, folder, IS_META | IS_FOLDER);
        return;
    }
    NSString *path = below(folder, c->name);
    const bool inner = c->what & FOLDER;
    Flags f = inner ? IS_FOLDER : IS_FILE;
    struct stat st;
    if (!inner && !lstat([path fileSystemRepresentation], &st) && S_ISLNK(st.st_mode)) f = IS_LINK;
    if (c->what & CREATED) f |= IS_CREATED;
    if (c->what & REMOVED) f |= IS_REMOVED;
    if (c->what & (MOVED_FROM | MOVED_TO)) f |= IS_RENAMED;
    if (c->what & MODIFIED) f |= IS_MODIFIED;
    if (c->what & ATTRIBUTES) f |= IS_META;
    note(s, s->flags & FILES ? path : folder, f);
    if (!inner) return;
    if (c->what & MOVED_FROM) forget(s, path);
    if (c->what & (CREATED | MOVED_TO)) watch(s, path, true);
}
static void look(Stream *s) {
    if (!s->running) return;
    _Alignas(8) char buffer[16384];
    for (ssize_t n; (n = read(s->watch, buffer, sizeof buffer)) > 0;) @autoreleasepool {
        for (ssize_t at = 0; at + (ssize_t)sizeof(Change) <= n;) {
            const Change *c = (const Change *)(buffer + at);
            changed(s, c);
            at += (ssize_t)(sizeof(Change) + c->length);
        }
    }
}

// ---- The interface
void FSEventStreamRetain(Stream *s) { if (s) s->references++; }
void FSEventStreamRelease(Stream *s) {
    if (!s || --s->references) return;
    if (s->context.release && s->context.x) s->context.release(s->context.x);
    [s->roots release]; [s->folders release]; [s->order release]; [s->events release];
    if (s->queue) dispatch_release(s->queue);
    if (s->loop) CFRelease(s->loop);
    if (s->mode) CFRelease(s->mode);
    dispatch_release(s->own);
    free(s);
}
Stream *FSEventStreamCreate(CFAllocatorRef a, Told told, const Context *context, CFArrayRef paths, uint64_t since, double latency, Flags flags) {
    if (!told || !paths || !CFArrayGetCount(paths)) return NULL;
    Stream *s = calloc(1, sizeof *s);
    s->references = 1;
    s->told = told;
    if (context) s->context = *context;
    if (s->context.retain && s->context.x) s->context.x = (void *)s->context.retain(s->context.x);
    NSMutableArray *roots = [NSMutableArray array];
    for (id p in (NSArray *)paths) {
        NSString *path = [p isKindOfClass:[NSURL class]] ? [p path] : p;
        while ([path length] > 1 && [path hasSuffix:@"/"]) path = [path substringToIndex:[path length] - 1];
        [roots addObject:path];
    }
    s->roots = [roots copy];
    s->since = since;
    s->last = since == SINCE_NOW ? FSEventsGetCurrentEventId() : since;
    s->latency = latency;
    s->flags = flags;
    s->watch = -1;
    s->folders = [[NSMutableDictionary alloc] init];
    s->order = [[NSMutableArray alloc] init];
    s->events = [[NSMutableDictionary alloc] init];
    s->own = dispatch_queue_create("folder events", NULL);
    return s;
}
// Programs keep what they saw of a disk by its number. There is one tree here.
Stream *FSEventStreamCreateRelativeToDevice(CFAllocatorRef a, Told told, const Context *context, dev_t device, CFArrayRef paths, uint64_t since, double latency, Flags flags) {
    NSMutableArray *whole = [NSMutableArray array];
    for (NSString *p in (NSArray *)paths) [whole addObject:[p hasPrefix:@"/"] ? p : [@"/" stringByAppendingString:p]];
    Stream *s = FSEventStreamCreate(a, told, context, (CFArrayRef)whole, since, latency, flags);
    if (s) s->relative = true;
    return s;
}
void FSEventStreamSetDispatchQueue(Stream *s, dispatch_queue_t q) {
    if (q) dispatch_retain(q);
    if (s->queue) dispatch_release(s->queue);
    s->queue = q;
}
void FSEventStreamScheduleWithRunLoop(Stream *s, CFRunLoopRef l, CFStringRef m) {
    CFRetain(l); CFRetain(m);
    if (s->loop) CFRelease(s->loop);
    if (s->mode) CFRelease(s->mode);
    s->loop = l; s->mode = m;
}
void FSEventStreamUnscheduleFromRunLoop(Stream *s, CFRunLoopRef l, CFStringRef m) {
    if (s->loop != l) return;
    CFRelease(s->loop); CFRelease(s->mode);
    s->loop = NULL; s->mode = NULL;
}
Boolean FSEventStreamStart(Stream *s) {
    if (s->running) return true;
    const int fd = mxe_watch_open();
    if (fd < 0) return false;
    dispatch_sync(s->own, ^{ @autoreleasepool {
        s->watch = fd;
        s->running = true;
        for (NSString *r in s->roots) watch(s, r, false);
        // What happened before is not known, so all of it may have changed.
        if (s->since != SINCE_NOW) { for (NSString *r in s->roots) note(s, r, SCAN); note(s, [s->roots objectAtIndex:0], HISTORY_DONE); }
    } });
    s->source = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, (uintptr_t)fd, 0, s->own);
    FSEventStreamRetain(s);
    dispatch_source_set_event_handler(s->source, ^{ @autoreleasepool { look(s); } });
    dispatch_source_set_cancel_handler(s->source, ^{ close(fd); FSEventStreamRelease(s); });
    dispatch_resume(s->source);
    return true;
}
void FSEventStreamStop(Stream *s) {
    if (!s->running) return;
    dispatch_sync(s->own, ^{ s->running = false; s->due = false; [s->folders removeAllObjects]; [s->order removeAllObjects]; [s->events removeAllObjects]; });
    dispatch_source_cancel(s->source);
    dispatch_release(s->source);
    s->source = NULL;
}
void FSEventStreamInvalidate(Stream *s) {
    FSEventStreamStop(s);
    FSEventStreamSetDispatchQueue(s, NULL);
    if (s->loop) FSEventStreamUnscheduleFromRunLoop(s, s->loop, s->mode);
}
void FSEventStreamFlushSync(Stream *s) {
    __block void (^work)(void) = nil;
    dispatch_sync(s->own, ^{ @autoreleasepool { look(s); work = [gathered(s) retain]; } });
    if (!work) return;
    if (s->queue) dispatch_sync(s->queue, work); else work();
    [work release];
}
uint64_t FSEventStreamFlushAsync(Stream *s) {
    dispatch_async(s->own, ^{ @autoreleasepool { look(s); tell(s); } });
    return s->last;
}
uint64_t FSEventStreamGetLatestEventId(const Stream *s) { return s->last; }
CFArrayRef FSEventStreamCopyPathsBeingWatched(const Stream *s) { return (CFArrayRef)[s->roots copy]; }
Boolean FSEventStreamSetExclusionPaths(Stream *s, CFArrayRef paths) { return false; }
void FSEventStreamShow(const Stream *s) { NSLog(@"stream of %@", s->roots); }
uint64_t FSEventsGetLastEventIdForDeviceBeforeTime(dev_t device, CFAbsoluteTime t) { return (uint64_t)((t + kCFAbsoluteTimeIntervalSince1970) * 1e6); }
CFUUIDRef FSEventsCopyUUIDForDevice(dev_t device) { return NULL; } // no history is kept
