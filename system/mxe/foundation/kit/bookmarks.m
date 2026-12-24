// Files that a program keeps the right to use, and folders that programs of one
// maker share. Programs run without a sandbox, so the right is always there.
#import "../private.h"

static const char begin[8] = "bookMXE1";
static NSError *error(int code, NSString *path) {
    return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:[NSDictionary dictionaryWithObject:path ? path : @"" forKey:NSFilePathErrorKey]];
}

@implementation NSURL (NSBookmarks)
- (NSData *)bookmarkDataWithOptions:(NSUInteger)o includingResourceValuesForKeys:(NSArray *)k relativeToURL:(NSURL *)u error:(NSError **)e {
    NSString *p = [self isFileURL] ? [self path] : nil;
    if (!p || ![[NSFileManager defaultManager] fileExistsAtPath:p]) {
        if (e) *e = error(p ? 260 : 262, p); // no such file, unsupported scheme
        return nil;
    }
    NSMutableData *d = [NSMutableData dataWithBytes:begin length:sizeof begin];
    [d appendData:[p dataUsingEncoding:NSUTF8StringEncoding]];
    return d;
}
+ (id)URLByResolvingBookmarkData:(NSData *)d options:(NSUInteger)o relativeToURL:(NSURL *)u bookmarkDataIsStale:(BOOL *)s error:(NSError **)e {
    if (s) *s = NO;
    NSString *p = nil;
    if ([d length] > sizeof begin && !memcmp([d bytes], begin, sizeof begin))
        p = [[[NSString alloc] initWithData:[d subdataWithRange:NSMakeRange(sizeof begin, [d length] - sizeof begin)] encoding:NSUTF8StringEncoding] autorelease];
    if (p && [[NSFileManager defaultManager] fileExistsAtPath:p]) return [NSURL fileURLWithPath:p];
    if (e) *e = error(p ? 4 : 259, p); // no such file, corrupt
    return nil;
}
- (BOOL)startAccessingSecurityScopedResource { return YES; }
- (void)stopAccessingSecurityScopedResource {}
@end

@implementation NSFileManager (NSContainers)
- (NSURL *)containerURLForSecurityApplicationGroupIdentifier:(NSString *)i {
    if (![i length] || [i rangeOfString:@"/"].location != NSNotFound || [i hasPrefix:@"."]) return nil;
    NSString *p = [[NSHomeDirectory() stringByAppendingPathComponent:@"Library/Group Containers"] stringByAppendingPathComponent:i];
    [self createDirectoryAtPath:p withIntermediateDirectories:YES attributes:nil error:NULL];
    return [NSURL fileURLWithPath:p isDirectory:YES];
}
@end

@implementation NSData (NSOldBase64)
- (NSString *)base64Encoding { return [self base64EncodedStringWithOptions:0]; }
- (id)initWithBase64Encoding:(NSString *)s { return [self initWithBase64EncodedString:s options:NSDataBase64DecodingIgnoreUnknownCharacters]; }
+ (id)dataWithBase64EncodedString:(NSString *)s { return [[[self alloc] initWithBase64EncodedString:s options:NSDataBase64DecodingIgnoreUnknownCharacters] autorelease]; }
@end
