// Pasteboards between the files of AppKit, and for HIServices.
#pragma once
#import <AppKit/AppKit.h>
@interface NSPasteboardItem () { @public NSMutableDictionary *_data, *_promised; NSMutableArray *_order; NSPasteboard *_board; }
// `b` has to set the data, when somebody asks for this type.
- (void)_promise:(void (^)(NSString *))b for:(NSString *)t;
- (void)_breakPromises;
- (BOOL)_isPromised:(NSString *)t;
@end
@interface NSPasteboard ()
- (NSPasteboardItem *)_item:(NSUInteger)n; // makes those that are missing
- (void)_has:(NSPasteboardItem *)i type:(NSString *)t;
- (NSArray *)_files; // their paths
@end
__attribute__((visibility("hidden"))) extern NSInteger clipboard_changes; // by other programs
__attribute__((visibility("hidden"))) NSString *clipboard_arrived(void); // once each, nil without
__attribute__((visibility("hidden"))) NSString *pasteboard_type(NSString *t); // the name of today
