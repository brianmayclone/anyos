// Exits 0 after checking Foundation string construction and Objective-C dispatch.
#include <stdio.h>
#include <sys/mman.h>
#include <unistd.h>
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

// Programs for Apple processors have pages of 16 KiB built in.
static int pages(void) {
    if (getpagesize() != 16384) return 0;
    for (int i = 0; i < 8; i++) {
        char *p = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
        if (p == MAP_FAILED || (unsigned long)p % 16384) return 0;
        p[16383] = 1;  // The whole page belongs to the program.
    }
    return 1;
}

int main(void) {
    if (!pages()) { puts("pages are not 16 KiB"); return 20; }
    @autoreleasepool {
        NSString *platform = [NSString stringWithUTF8String:"ARM64"];
        NSString *message = [@"MXE Foundation " stringByAppendingString:platform];
        if (![message isEqualToString:@"MXE Foundation ARM64"]) return 11;
        char buffer[64];
        if (snprintf(buffer, sizeof buffer, "%s %d", [message UTF8String], 42) < 0 ||
            strcmp(buffer, "MXE Foundation ARM64 42")) return 13;
        if (puts([[message stringByAppendingString:@" OK"] UTF8String]) < 0) return 12;
    }
    return 0;
}
