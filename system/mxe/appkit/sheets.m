// Sheets whose end is told with a selector, as before blocks.
#import "view.h"
#include <objc/message.h>
typedef void (*Ended)(id, SEL, id, NSInteger, void *);

@implementation NSApplication (NSOldSheets)
- (void)beginSheet:(NSWindow *)s modalForWindow:(NSWindow *)w modalDelegate:(id)d didEndSelector:(SEL)e contextInfo:(void *)x {
    if (!w) { [s makeKeyAndOrderFront:nil]; return; }
    [w beginSheet:s completionHandler:^(NSModalResponse r) { if (e) ((Ended)objc_msgSend)(d, e, s, r, x); }];
}
- (void)endSheet:(NSWindow *)s { [self endSheet:s returnCode:0]; }
- (void)endSheet:(NSWindow *)s returnCode:(NSInteger)r {
    if ([s sheetParent]) [[s sheetParent] endSheet:s returnCode:r]; else [s orderOut:nil];
}
@end

@implementation NSSavePanel (NSOldSheets)
- (NSString *)directory { return [[self directoryURL] path]; }
- (void)beginSheetForDirectory:(NSString *)p file:(NSString *)f modalForWindow:(NSWindow *)w modalDelegate:(id)d didEndSelector:(SEL)e contextInfo:(void *)x {
    if (p) [self setDirectory:p];
    if (f) [self setNameFieldStringValue:f];
    [self beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) { if (e) ((Ended)objc_msgSend)(d, e, self, r, x); }];
}
@end
@implementation NSOpenPanel (NSOldSheets)
- (NSInteger)runModalForTypes:(NSArray *)t { [self setAllowedFileTypes:t]; return [self runModal]; }
- (NSInteger)runModalForDirectory:(NSString *)p file:(NSString *)f types:(NSArray *)t { [self setAllowedFileTypes:t]; return [self runModalForDirectory:p file:f]; }
- (void)beginSheetForDirectory:(NSString *)p file:(NSString *)f types:(NSArray *)t modalForWindow:(NSWindow *)w modalDelegate:(id)d didEndSelector:(SEL)e contextInfo:(void *)x {
    [self setAllowedFileTypes:t];
    [self beginSheetForDirectory:p file:f modalForWindow:w modalDelegate:d didEndSelector:e contextInfo:x];
}
@end
