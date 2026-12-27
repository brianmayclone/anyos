// Names for types that nobody has declared: "dyn." and the tag in groups of five bits.
#import "dynamictypes.h"
#include <string.h>

static const char digits[] = "abcdefghkmnpqrstuvwxyz0123456789";
static NSString *const start = @"dyn.a";

// Which kind of tag it is, as one character in front of it.
static char mark(NSString *kind) {
    NSArray *all = @[@"public.filename-extension", @"com.apple.ostype", @"public.mime-type", @"com.apple.nspboard-type"];
    const NSUInteger i = [all indexOfObject:kind];
    return i == NSNotFound ? 0 : (char)('1' + i);
}

NSString *dynamic_type(NSString *kind, NSString *tag) {
    const char m = mark(kind);
    if (!m || ![tag length]) return nil;
    NSMutableString *s = [[NSMutableString alloc] initWithString:start];
    NSData *d = [[NSString stringWithFormat:@"?%c=%@", m, tag] dataUsingEncoding:NSUTF8StringEncoding];
    const uint8_t *p = [d bytes];
    uint32_t bits = 0;
    int have = 0;
    for (NSUInteger i = 0; i < [d length]; i++) {
        bits = bits << 8 | p[i];
        for (have += 8; have >= 5; have -= 5) [s appendFormat:@"%c", digits[bits >> (have - 5) & 31]];
    }
    if (have) [s appendFormat:@"%c", digits[bits << (5 - have) & 31]];
    return s;
}

NSString *dynamic_tag(NSString *name, NSString *kind) {
    const char m = mark(kind);
    if (!m || ![name hasPrefix:start]) return nil;
    NSMutableData *d = [NSMutableData data];
    uint32_t bits = 0;
    int have = 0;
    for (const char *p = [[name substringFromIndex:[start length]] UTF8String]; *p; p++) {
        const char *at = strchr(digits, *p);
        if (!at) return nil;
        bits = bits << 5 | (uint32_t)(at - digits);
        have += 5;
        if (have < 8) continue;
        have -= 8;
        const uint8_t byte = (uint8_t)(bits >> have);
        [d appendBytes:&byte length:1];
    }
    NSString *s = [[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] autorelease];
    NSString *front = [NSString stringWithFormat:@"?%c=", m];
    return [s hasPrefix:front] ? [s substringFromIndex:3] : nil;
}
