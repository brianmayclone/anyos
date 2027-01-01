// Run each operation in a separate process to exclude local NSPasteboard state.
#import <AppKit/AppKit.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { limit = 1024 * 1024 };
static char sample[limit + 1];

static void probe(const char *mode) {
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    for (size_t i = 0; i < limit; i++) sample[i] = 'a' + i % 26;
    // Cross the old boundary in a multibyte character, and end with one too.
    memcpy(sample + 65535, "🐧", 4);
    memcpy(sample + limit - 2, "ñ", 2);
    if (!strcmp(mode, "read")) {
        NSString *s = [board stringForType:NSPasteboardTypeString];
        NSData *bytes = [s dataUsingEncoding:NSUTF8StringEncoding];
        BOOL ok = bytes.length == limit && !memcmp(bytes.bytes, sample, limit);
        printf("MXE clipboard read bytes=%lu match=%d\n", (unsigned long)bytes.length, ok);
        fflush(stdout);
        exit(ok ? 0 : 1);
    }
    size_t size = limit;
    if (!strcmp(mode, "oversize")) {
        sample[0] = 'X'; // A truncated replacement would also fail the byte comparison.
        sample[size++] = '!';
    }
    NSString *s = [[NSString alloc] initWithBytes:sample length:size encoding:NSUTF8StringEncoding];
    [board clearContents];
    if (!s || ![board setString:s forType:NSPasteboardTypeString]) exit(2);
    printf("MXE clipboard offered bytes=%lu\n", (unsigned long)size);
    fflush(stdout);
    [NSTimer scheduledTimerWithTimeInterval:1 repeats:NO block:^(NSTimer *timer) { exit(0); }];
}

int main(int argc, char **argv) {
    if (argc != 2 || (strcmp(argv[1], "read") && strcmp(argv[1], "write") &&
                      strcmp(argv[1], "oversize"))) return 3;
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(300, 300, 420, 260)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.title = @"MXE clipboard";
        [window makeKeyAndOrderFront:nil];
        [NSTimer scheduledTimerWithTimeInterval:2 repeats:NO block:^(NSTimer *timer) {
            probe(argv[1]);
        }];
        [NSApp run];
    }
    return 4;
}
