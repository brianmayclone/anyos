// Editing the text of a cell. The desktop has its own editor in tables; these
// are for programs that place an editor themselves, or change where it is.
#import "view.h"

@implementation NSCell (NSEditing)
- (NSText *)setUpFieldEditorAttributes:(NSText *)t { [t setFont:[self font]]; return t; }
- (void)_place:(NSText *)t in:(NSRect)r view:(NSView *)v delegate:(id)d {
    [self setUpFieldEditorAttributes:t];
    [t setString:[self stringValue]];
    [t setDelegate:d];
    [t setFrame:[self titleRectForBounds:r]];
    if ([t superview] != v) [v addSubview:t];
    [[v window] makeFirstResponder:t];
}
- (void)editWithFrame:(NSRect)r inView:(NSView *)v editor:(NSText *)t delegate:(id)d event:(NSEvent *)e {
    if (t && v) [self _place:t in:r view:v delegate:d];
}
- (void)selectWithFrame:(NSRect)r inView:(NSView *)v editor:(NSText *)t delegate:(id)d start:(NSInteger)s length:(NSInteger)n {
    if (!t || !v) return;
    [self _place:t in:r view:v delegate:d];
    [t setSelectedRange:NSMakeRange((NSUInteger)s, (NSUInteger)n)];
}
- (void)endEditing:(NSText *)t { [t setDelegate:nil]; [t removeFromSuperview]; }
- (NSCellHitResult)hitTestForEvent:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v {
    const NSPoint p = [v convertPoint:[e locationInWindow] fromView:nil];
    if (!NSPointInRect(p, r)) return NSCellHitNone;
    return NSCellHitContentArea | ([self isEditable] && NSPointInRect(p, [self titleRectForBounds:r]) ? NSCellHitEditableTextArea : 0);
}
@end

@implementation NSControl (NSEditing)
- (NSText *)currentEditor { return nil; }
- (BOOL)abortEditing { return NO; }
- (void)validateEditing {}
@end
