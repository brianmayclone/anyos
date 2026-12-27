// A program with a window that writes down which documents it is asked to open.
// Started with a document, and then asked again while it runs.
//   opener.app, see tests/compat/mxe_documents.py
#import <AppKit/AppKit.h>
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

int main(int n, char **words) { @autoreleasepool { NSApplication *app = [NSApplication sharedApplication]; Opener *o = strstr(words[0], "Addresses") ? [Addresses new] : [Opener new]; [app setDelegate:o]; [app run]; } return 0; }
