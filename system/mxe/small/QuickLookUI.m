// The preview of files. There is no window for it yet.
#import <AppKit/AppKit.h>
@interface QLPreviewPanel : NSPanel
@property (assign) id dataSource;
@property NSInteger currentPreviewItemIndex;
@end
@implementation QLPreviewPanel
+ (QLPreviewPanel *)sharedPreviewPanel { return nil; } + (BOOL)sharedPreviewPanelExists { return NO; } - (void)reloadData { } - (void)refreshCurrentPreviewItem { } - (void)updateController { }
@end
