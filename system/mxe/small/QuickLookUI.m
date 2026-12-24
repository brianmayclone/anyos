// The preview of files. The desktop shows it: the panel opens the chosen file
// in the program of anyOS for it.
#import <AppKit/AppKit.h>
@protocol QLPreviewItem <NSObject>
@property (readonly) NSURL *previewItemURL;
@end
@class QLPreviewPanel;
@interface NSObject (QLPreviewPanelSource)
- (NSInteger)numberOfPreviewItemsInPreviewPanel:(QLPreviewPanel *)p;
- (id<QLPreviewItem>)previewPanel:(QLPreviewPanel *)p previewItemAtIndex:(NSInteger)i;
- (BOOL)acceptsPreviewPanelControl:(QLPreviewPanel *)p;
- (void)beginPreviewPanelControl:(QLPreviewPanel *)p;
- (void)endPreviewPanelControl:(QLPreviewPanel *)p;
@end
@interface QLPreviewPanel : NSPanel
@property (assign) id dataSource;
@property (assign) id currentController;
@property (nonatomic) NSInteger currentPreviewItemIndex;
@end

@implementation QLPreviewPanel
static QLPreviewPanel *panel;
+ (QLPreviewPanel *)sharedPreviewPanel { if (!panel) panel = [[self alloc] init]; return panel; }
+ (BOOL)sharedPreviewPanelExists { return panel != nil; }

// The first object after the focused one that wants to control the panel.
- (void)updateController {
    NSResponder *r = [[NSApp keyWindow] firstResponder];
    while (r && !([r respondsToSelector:@selector(acceptsPreviewPanelControl:)] && [r acceptsPreviewPanelControl:self])) r = [r nextResponder];
    if (r == _currentController) return;
    if ([_currentController respondsToSelector:@selector(endPreviewPanelControl:)]) [_currentController endPreviewPanelControl:self];
    _currentController = r;
    if ([r respondsToSelector:@selector(beginPreviewPanelControl:)]) [r beginPreviewPanelControl:self];
}
- (id)currentPreviewItem {
    if (!_dataSource || _currentPreviewItemIndex < 0 || _currentPreviewItemIndex >= [_dataSource numberOfPreviewItemsInPreviewPanel:self]) return nil;
    return [_dataSource previewPanel:self previewItemAtIndex:_currentPreviewItemIndex];
}
- (void)refreshCurrentPreviewItem {}
- (void)reloadData {}
- (void)orderFront:(id)s {
    [self updateController];
    NSURL *u = [[self currentPreviewItem] previewItemURL];
    if ([u isFileURL]) [[NSWorkspace sharedWorkspace] openURL:u];
}
- (void)makeKeyAndOrderFront:(id)s { [self orderFront:s]; }
- (void)orderOut:(id)s {}
- (BOOL)isVisible { return NO; }
@end
