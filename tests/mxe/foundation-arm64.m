// Exits 0 after checking Foundation string construction and Objective-C dispatch.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

int main(void) {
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
