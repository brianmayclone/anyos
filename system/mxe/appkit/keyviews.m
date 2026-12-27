// The order in which the tab key visits the views of a window.
#import "view.h"

// Reads like a text: from the top to the bottom, in a row from the left.
static NSInteger reading(NSView *a, NSView *b, void *root) {
    const NSRect p = [a convertRect:[a bounds] toView:root], q = [b convertRect:[b bounds] toView:root];
    const CGFloat rows = NSMidY(q) - NSMidY(p);
    if (fabs(rows) > fmin(p.size.height, q.size.height) / 2) return rows < 0 ? NSOrderedAscending : NSOrderedDescending;
    return p.origin.x < q.origin.x ? NSOrderedAscending : p.origin.x > q.origin.x ? NSOrderedDescending : NSOrderedSame;
}
static void collect(NSView *v, NSMutableArray *all) {
    for (NSView *s in [[v subviews] sortedArrayUsingFunction:reading context:v]) {
        [all addObject:s];
        collect(s, all);
    }
}

@implementation NSWindow (NSKeyViews)
- (void)recalculateKeyViewLoop {
    NSView *root = [self contentView];
    if (!root) return;
    NSMutableArray *all = [NSMutableArray arrayWithObject:root];
    collect(root, all);
    const NSUInteger n = [all count];
    for (NSUInteger i = 0; i < n; i++) [[all objectAtIndex:i] setNextKeyView:[all objectAtIndex:(i + 1) % n]];
}
// To the next or the previous view that takes keys, as the tab key does.
- (void)_from:(NSView *)v back:(BOOL)back {
    NSView *next = back ? [v previousValidKeyView] : [v nextValidKeyView];
    if (next) [self makeFirstResponder:next];
}
- (NSUInteger)keyViewSelectionDirection { return 0; }
- (void)selectNextKeyView:(id)sender {
    id v = [self firstResponder];
    [self _from:[v isKindOfClass:[NSView class]] ? v : [self contentView] back:NO];
}
- (void)selectPreviousKeyView:(id)sender {
    id v = [self firstResponder];
    [self _from:[v isKindOfClass:[NSView class]] ? v : [self contentView] back:YES];
}
@end

@implementation NSView (NSKeyViews)
- (BOOL)canBecomeKeyView { return [self acceptsFirstResponder] && [self window] && ![self isHiddenOrHasHiddenAncestor]; }
@end
