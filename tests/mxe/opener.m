// A program with a window that writes down which documents it is asked to open.
// Started with a document, and then asked again while it runs.
//   opener.app, see tests/compat/mxe_documents.py
#import <AppKit/AppKit.h>
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static void note(const char *what, NSString *path) {
  FILE *f = fopen("/Users/Shared/opened.txt", "a"); if (!f) return;
  const BOOL there = [[NSFileManager defaultManager] fileExistsAtPath:path];
  fprintf(f, "%d %s %s %s\n", getpid(), what, there ? "found" : "missing", [path UTF8String]); fclose(f);
}

@interface Opener : NSObject <NSApplicationDelegate> { NSWindow *window; }
@end
@implementation Opener
- (void)applicationDidFinishLaunching:(NSNotification *)n {
  window = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 300, 120) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
  [window setTitle:@"Opener"]; [window makeKeyAndOrderFront:nil]; note("ready", @"/");
}
- (void)application:(NSApplication *)a openFiles:(NSArray<NSString *> *)all { for (NSString *f in all) note("file", f); }
@end
// Newer programs take addresses. Then nobody asks for the older method.
@interface Addresses : Opener @end
@implementation Addresses
- (void)application:(NSApplication *)a openURLs:(NSArray<NSURL *> *)all { for (NSURL *u in all) note("address", [u path]); }
@end

// EventProbe reads the launch event as a Carbon client would. Each document
// contains "MXE 2909\n". A script can use --expect=0 or --expect=1 in its
// first line: its own path follows the option and is not a document.
#pragma pack(push, 2)
typedef struct { uint32_t type; void **data; } Desc;
#pragma pack(pop)
static OSErr (*parameter)(const Desc *, uint32_t, uint32_t, Desc *);
static OSErr (*countItems)(const Desc *, long *);
static OSErr (*item)(const Desc *, long, uint32_t, uint32_t *, Desc *);
static long (*sizeOfData)(const Desc *);
static OSErr (*getData)(const Desc *, void *, long), (*dispose)(Desc *);

static BOOL document(const Desc *value, const char *expected) {
  char bytes[8192];
  long size = sizeOfData(value);
  if (value->type != 'furl' || size <= 0 || size > (long)sizeof bytes || getData(value, bytes, size)) return NO;
  NSString *address = [[NSString alloc] initWithBytes:bytes length:size encoding:NSUTF8StringEncoding];
  NSURL *url = address ? [NSURL URLWithString:address] : nil;
  if (!url.isFileURL || ![url.path isEqual:[NSString stringWithUTF8String:expected]]) return NO;
  NSData *data = [NSData dataWithContentsOfFile:url.path];
  return data.length == 9 && !memcmp(data.bytes, "MXE 2909\n", 9);
}

@interface EventProbe : NSObject <NSApplicationDelegate> {
  @public int expected, events; char **files; BOOL passed;
}
@end
@implementation EventProbe
- (void)opened:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
  if (++events != 1 || !expected || ![event respondsToSelector:@selector(aeDesc)]) return;
  NSAppleEventManager *manager = [NSAppleEventManager sharedAppleEventManager];
  if (manager.currentAppleEvent != event || !reply || manager.currentReplyAppleEvent != reply ||
      event.eventClass != 'aevt' || event.eventID != 'odoc') return;
  const Desc *raw = (const Desc *)event.aeDesc;
  Desc list = {0};
  if (!raw || raw->type != 'aevt' || parameter(raw, '----', 'list', &list)) return;
  // The initializer takes ownership. Read the copy after the original is gone.
  __attribute__((objc_precise_lifetime)) NSAppleEventDescriptor *copy;
  @autoreleasepool {
    NSAppleEventDescriptor *owner = [[NSAppleEventDescriptor alloc] initWithAEDescNoCopy:(const struct AEDesc *)&list];
    if (!owner) return;
    copy = [owner copy];
  }
  const Desc *saved = (const Desc *)copy.aeDesc;
  long count = 0;
  if (!saved || saved->type != 'list' || countItems(saved, &count) || count != expected) return;
  Desc invalid = {0};
  if (item(saved, 0, 'furl', NULL, &invalid) != -1719) { dispose(&invalid); return; }
  passed = YES;
  for (long i = 1; passed && i <= count; i++) {
    Desc value = {0};
    uint32_t key = 0;
    if (item(saved, i, 'furl', &key, &value)) { passed = NO; break; }
    passed = document(&value, files[i - 1]);
    if (dispose(&value)) passed = NO;
  }
}
- (void)applicationDidFinishLaunching:(NSNotification *)n { [NSApp stop:nil]; }
@end

static int probe(NSApplication *app, int n, char **words) {
  EventProbe *p = [EventProbe new];
  if (n > 1 && !strncmp(words[1], "--expect=", 9)) {
    if ((n != 3 || strcmp(words[1], "--expect=0")) && (n != 4 || strcmp(words[1], "--expect=1"))) {
      puts("FAIL EventProbe arguments"); return 1;
    }
    words += 2; n -= 2;
  }
  p->expected = n - 1; p->files = words + 1;
  void *c = dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", RTLD_NOW);
  if (!c) { puts("FAIL EventProbe CoreServices"); return 1; }
#define LOAD(var, name) if (!(var = dlsym(c, #name))) { puts("FAIL EventProbe " #name); return 1; }
  LOAD(parameter, AEGetParamDesc)
  LOAD(countItems, AECountItems)
  LOAD(item, AEGetNthDesc)
  LOAD(sizeOfData, AEGetDescDataSize)
  LOAD(getData, AEGetDescData)
  LOAD(dispose, AEDisposeDesc)
#undef LOAD
  NSAppleEventManager *manager = [NSAppleEventManager sharedAppleEventManager];
  [manager setEventHandler:p andSelector:@selector(opened:reply:) forEventClass:'aevt' andEventID:'odoc'];
  [app setDelegate:p]; [app run];
  [manager removeEventHandlerForEventClass:'aevt' andEventID:'odoc'];
  BOOL ok = p->expected ? p->events == 1 && p->passed : p->events == 0;
  if (manager.currentAppleEvent || manager.currentReplyAppleEvent) ok = NO;
  printf("%s EventProbe %d events=%d\n", ok ? "PASS" : "FAIL", p->expected, p->events);
  fflush(stdout);
  return !ok;
}

int main(int n, char **words) { @autoreleasepool {
  NSApplication *app = [NSApplication sharedApplication];
  if (strstr(words[0], "EventProbe")) return probe(app, n, words);
  Opener *o = strstr(words[0], "Addresses") ? [Addresses new] : [Opener new]; [app setDelegate:o]; [app run];
} return 0; }
