// Views side by side, or one above the other, with a line between them that
// can be moved. Hidden views count as collapsed and take no room.
#import "kit.h"
#import <AppKit/NSSplits.h>

NSNotificationName const NSSplitViewDidResizeSubviewsNotification = @"NSSplitViewDidResizeSubviewsNotification",
    NSSplitViewWillResizeSubviewsNotification = @"NSSplitViewWillResizeSubviewsNotification";
const CGFloat NSSplitViewItemUnspecifiedDimension = -1;

@interface NSSplitViewItem () { @public NSSplitViewController *_owner; CGFloat _minimumThickness, _maximumThickness; BOOL _collapsed; } @end
@interface NSSplitViewController (MXE)
- (NSSplitViewItem *)_itemOf:(NSView *)v;
@end

@interface NSSplitView () { @public NSInteger _held; BOOL _added; NSSplitViewController *_controller; NSMutableDictionary *_holding; } @end
@implementation NSSplitView
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _held = -1; _dividerStyle = NSSplitViewDividerStyleThick; } return self; }
- (id)initWithCoder:(NSCoder *)c {
    if (!(self = [super initWithCoder:c])) return nil;
    _held = -1;
    _vertical = [c decodeBoolForKey:@"NSIsVertical"];
    if ([c containsValueForKey:@"NSDividerStyle"]) _dividerStyle = [c decodeIntegerForKey:@"NSDividerStyle"];
    _autosaveName = [[c decodeObjectForKey:@"NSAutosaveName"] copy];
    return self;
}
- (void)dealloc { [_autosaveName release]; [_dividerColor release]; [_holding release]; [super dealloc]; }
- (BOOL)isFlipped { return YES; }
- (CGFloat)dividerThickness { return _dividerStyle == NSSplitViewDividerStyleThin ? 1 : 6; }
- (NSArray *)arrangedSubviews { return [self subviews]; }
- (void)insertArrangedSubview:(NSView *)v atIndex:(NSInteger)i {
    NSArray *a = [self subviews];
    if (i >= 0 && (NSUInteger)i < [a count]) [self addSubview:v positioned:-1 relativeTo:[a objectAtIndex:(NSUInteger)i]]; else [self addSubview:v];
    // A controller adds several: the first must not take all the room.
    if (_controller) { _added = YES; [self setNeedsLayout:YES]; } else [self adjustSubviews];
}
- (void)layout { if (_added) [self adjustSubviews]; [super layout]; }
- (void)addArrangedSubview:(NSView *)v { [self insertArrangedSubview:v atIndex:NSIntegerMax]; }
- (void)removeArrangedSubview:(NSView *)v { if ([v superview] == self) { [v removeFromSuperview]; [self adjustSubviews]; } }
- (BOOL)isSubviewCollapsed:(NSView *)v { return [v isHidden]; }
- (void)setHoldingPriority:(NSLayoutPriority)p forSubviewAtIndex:(NSInteger)i { if (!_holding) _holding = [[NSMutableDictionary alloc] init]; [_holding setObject:@(p) forKey:@(i)]; }
- (NSLayoutPriority)holdingPriorityForSubviewAtIndex:(NSInteger)i { NSNumber *n = [_holding objectForKey:@(i)]; return n ? [n floatValue] : 250; }

- (NSArray *)_shown { NSMutableArray *a = [NSMutableArray array]; for (NSView *v in [self subviews]) if (![v isHidden]) [a addObject:v]; return a; }
- (CGFloat)_room { return _vertical ? self.bounds.size.width : self.bounds.size.height; }
- (CGFloat)_length:(NSView *)v { NSSize s = v.frame.size; return _vertical ? s.width : s.height; }
- (CGFloat)_least:(NSView *)v { CGFloat t = [[_controller _itemOf:v] minimumThickness]; return fmax(t, 0); }
- (CGFloat)_most:(NSView *)v { NSSplitViewItem *i = [_controller _itemOf:v]; return i && i.maximumThickness >= 0 ? i.maximumThickness : CGFLOAT_MAX; }

- (void)_put:(const CGFloat *)size of:(NSArray *)a {
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    [center postNotificationName:NSSplitViewWillResizeSubviewsNotification object:self];
    CGFloat at = 0;
    NSSize all = self.bounds.size;
    for (NSUInteger i = 0; i < [a count]; i++) {
        [[a objectAtIndex:i] setFrame:_vertical ? NSMakeRect(at, 0, size[i], all.height) : NSMakeRect(0, at, all.width, size[i])];
        at += size[i] + [self dividerThickness];
    }
    [self setNeedsDisplay:YES];
    NSNotification *n = [NSNotification notificationWithName:NSSplitViewDidResizeSubviewsNotification object:self];
    [center postNotification:n];
    if ([_delegate respondsToSelector:@selector(splitViewDidResizeSubviews:)]) [_delegate splitViewDidResizeSubviews:n];
}
// Without a controller all views keep their share. With one, those that hold
// their size least take the difference first, within their limits.
- (void)adjustSubviews {
    NSArray *a = [self _shown];
    NSUInteger n = [a count];
    _added = NO;
    if (!n) return;
    CGFloat size[n], sum = 0, room = fmax(0, [self _room] - [self dividerThickness] * (CGFloat)(n - 1));
    for (NSUInteger i = 0; i < n; i++) {
        NSView *v = [a objectAtIndex:i];
        size[i] = [self _length:v];
        if (_controller) size[i] = fmin(fmax(size[i], [self _least:v]), [self _most:v]);
        sum += size[i];
    }
    if (!_controller) for (NSUInteger i = 0; i < n; i++) size[i] = sum > 0 ? size[i] * room / sum : room / n;
    else {
        CGFloat rest = room - sum;
        BOOL done[n];
        memset(done, 0, sizeof done);
        for (NSUInteger turn = 0; turn < n && fabs(rest) > .01; turn++) {
            NSUInteger k = n;
            for (NSUInteger i = n; i--;) if (!done[i] && (k == n || [[_controller _itemOf:[a objectAtIndex:i]] holdingPriority] < [[_controller _itemOf:[a objectAtIndex:k]] holdingPriority])) k = i;
            NSView *v = [a objectAtIndex:k];
            CGFloat now = fmin(fmax(size[k] + rest, [self _least:v]), [self _most:v]);
            rest -= now - size[k]; size[k] = now; done[k] = YES;
        }
        // The window is smaller than the limits allow.
        if (rest < 0) size[n - 1] = fmax(0, size[n - 1] + rest); else size[n - 1] += rest;
    }
    [self _put:size of:a];
}
- (void)resizeSubviewsWithOldSize:(NSSize)o {
    if ([_delegate respondsToSelector:@selector(splitView:resizeSubviewsWithOldSize:)]) [_delegate splitView:self resizeSubviewsWithOldSize:o];
    else [self adjustSubviews];
}
- (void)setPosition:(CGFloat)p ofDividerAtIndex:(NSInteger)i {
    NSArray *a = [self _shown];
    NSUInteger n = [a count];
    if (i < 0 || (NSUInteger)i + 1 >= n) return;
    CGFloat size[n], start = 0;
    for (NSUInteger k = 0; k < n; k++) { size[k] = [self _length:[a objectAtIndex:k]]; if (k < (NSUInteger)i) start += size[k] + [self dividerThickness]; }
    NSView *before = [a objectAtIndex:(NSUInteger)i], *after = [a objectAtIndex:(NSUInteger)i + 1];
    CGFloat both = size[i] + size[i + 1];
    CGFloat low = start + fmax([self _least:before], both - [self _most:after]), high = start + fmin([self _most:before], both - [self _least:after]);
    if ([_delegate respondsToSelector:@selector(splitView:constrainMinCoordinate:ofSubviewAt:)]) low = [_delegate splitView:self constrainMinCoordinate:low ofSubviewAt:i];
    if ([_delegate respondsToSelector:@selector(splitView:constrainMaxCoordinate:ofSubviewAt:)]) high = [_delegate splitView:self constrainMaxCoordinate:high ofSubviewAt:i];
    size[i] = fmin(fmax(0, fmin(fmax(p, low), high) - start), both);
    size[i + 1] = both - size[i];
    [self _put:size of:a];
}

- (NSInteger)_lineAt:(NSPoint)p {
    CGFloat x = _vertical ? p.x : p.y, at = 0;
    NSArray *a = [self _shown];
    for (NSUInteger i = 0; i + 1 < [a count]; i++) {
        at += [self _length:[a objectAtIndex:i]];
        if (x >= at - 2 && x <= at + [self dividerThickness] + 2) return (NSInteger)i;
        at += [self dividerThickness];
    }
    return -1;
}
- (NSView *)hitTest:(NSPoint)p { NSView *v = [super hitTest:p]; return v && [self _lineAt:[self convertPoint:p fromView:[self superview]]] >= 0 ? self : v; }
- (void)mouseDown:(NSEvent *)e { _held = [self _lineAt:[self convertPoint:[e locationInWindow] fromView:nil]]; }
- (void)mouseDragged:(NSEvent *)e { NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; if (_held >= 0) [self setPosition:_vertical ? p.x : p.y ofDividerAtIndex:_held]; }
- (void)drawRect:(NSRect)r {
    NSArray *a = [self _shown];
    CGFloat t = [self dividerThickness];
    for (NSUInteger i = 0; i + 1 < [a count]; i++) {
        NSRect f = [[a objectAtIndex:i] frame];
        [self drawDividerInRect:_vertical ? NSMakeRect(NSMaxX(f), 0, t, self.bounds.size.height) : NSMakeRect(0, NSMaxY(f), self.bounds.size.width, t)];
    }
}
- (void)drawDividerInRect:(NSRect)r {
    [_dividerColor ? _dividerColor : [NSColor separatorColor] set];
    NSRectFill(_vertical ? NSMakeRect(NSMidX(r) - .5, r.origin.y, 1, r.size.height) : NSMakeRect(r.origin.x, NSMidY(r) - .5, r.size.width, 1));
}
@end

@implementation NSSplitViewItem
- (id)init {
    if ((self = [super init])) { _minimumThickness = _maximumThickness = _preferredThicknessFraction = _automaticMaximumThickness = NSSplitViewItemUnspecifiedDimension; _holdingPriority = 250; }
    return self;
}
+ (id)splitViewItemWithViewController:(NSViewController *)c { NSSplitViewItem *i = [[[self alloc] init] autorelease]; i.viewController = c; return i; }
+ (id)sidebarWithViewController:(NSViewController *)c {
    NSSplitViewItem *i = [self splitViewItemWithViewController:c];
    i->_behavior = NSSplitViewItemBehaviorSidebar; i.canCollapse = YES; i.minimumThickness = 100; i.holdingPriority = 260;
    return i;
}
+ (id)contentListWithViewController:(NSViewController *)c { NSSplitViewItem *i = [self splitViewItemWithViewController:c]; i->_behavior = NSSplitViewItemBehaviorContentList; i.holdingPriority = 255; return i; }
- (void)dealloc { [_viewController release]; [super dealloc]; }
- (id)animator { return self; }
- (void)setMinimumThickness:(CGFloat)t { _minimumThickness = t; [[_owner splitView] adjustSubviews]; }
- (CGFloat)minimumThickness { return _minimumThickness; }
- (void)setMaximumThickness:(CGFloat)t { _maximumThickness = t; [[_owner splitView] adjustSubviews]; }
- (CGFloat)maximumThickness { return _maximumThickness; }
- (BOOL)isCollapsed { return _collapsed; }
- (void)setCollapsed:(BOOL)c {
    if (c == _collapsed) return;
    [self willChangeValueForKey:@"collapsed"];
    _collapsed = c;
    [[_viewController view] setHidden:c];
    [[_owner splitView] adjustSubviews];
    [self didChangeValueForKey:@"collapsed"];
}
@end

@implementation NSSplitViewController { NSSplitView *_split; NSMutableArray *_items; }
- (NSMutableArray *)_all { if (!_items) _items = [[NSMutableArray alloc] init]; return _items; }
- (void)dealloc { for (NSSplitViewItem *i in _items) i->_owner = nil; if (_split) { _split->_controller = nil; if (_split.delegate == self) _split.delegate = nil; } [_split release]; [_items release]; [super dealloc]; }
- (NSSplitView *)splitView {
    if (!_split) {
        NSSplitView *s = [[[NSSplitView alloc] initWithFrame:NSMakeRect(0, 0, 400, 300)] autorelease];
        s.vertical = YES; s.dividerStyle = NSSplitViewDividerStyleThin;
        [self setSplitView:s];
    }
    return _split;
}
- (void)setSplitView:(NSSplitView *)s {
    if (s == _split) return;
    if (_split) _split->_controller = nil;
    [_split release];
    _split = [s retain];
    s->_controller = self;
    s.delegate = self;
}
- (void)loadView { [self setView:[self splitView]]; }
- (NSSplitViewItem *)_itemOf:(NSView *)v { for (NSSplitViewItem *i in _items) if ([i.viewController isViewLoaded] && i.viewController.view == v) return i; return nil; }
- (NSSplitViewItem *)splitViewItemForViewController:(NSViewController *)c { for (NSSplitViewItem *i in _items) if (i.viewController == c) return i; return nil; }
- (NSArray *)splitViewItems { return [[[self _all] copy] autorelease]; }
- (void)setSplitViewItems:(NSArray *)a { for (NSSplitViewItem *i in [self splitViewItems]) if (![a containsObject:i]) [self removeSplitViewItem:i]; for (NSSplitViewItem *i in a) if (![_items containsObject:i]) [self addSplitViewItem:i]; }
- (void)insertSplitViewItem:(NSSplitViewItem *)i atIndex:(NSInteger)n {
    [[self _all] insertObject:i atIndex:(NSUInteger)n];
    i->_owner = self;
    NSView *v = i.viewController.view;
    [v setTranslatesAutoresizingMaskIntoConstraints:YES];
    [v setHidden:i.collapsed];
    if (i.preferredThicknessFraction > 0) { CGFloat t = [[self splitView] _room] * i.preferredThicknessFraction; [v setFrameSize:_split.vertical ? NSMakeSize(t, v.frame.size.height) : NSMakeSize(v.frame.size.width, t)]; }
    [[self splitView] insertArrangedSubview:v atIndex:n];
}
- (void)addSplitViewItem:(NSSplitViewItem *)i { [self insertSplitViewItem:i atIndex:(NSInteger)[[self _all] count]]; }
- (void)removeSplitViewItem:(NSSplitViewItem *)i {
    if (![_items containsObject:i]) return;
    [[i retain] autorelease];
    i->_owner = nil;
    [_items removeObjectIdenticalTo:i];
    [_split removeArrangedSubview:i.viewController.view];
}
- (IBAction)toggleSidebar:(id)sender { for (NSSplitViewItem *i in _items) if (i.behavior == NSSplitViewItemBehaviorSidebar) { i.collapsed = !i.collapsed; return; } }
@end
