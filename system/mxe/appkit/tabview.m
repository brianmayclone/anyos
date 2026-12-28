// Views that show one of several pages, with the tabs of libanyui.
#import "view.h"
#define KEEP(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { [field autorelease]; field = [v retain]; [self _pass:@#get]; }
#define PLAIN(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }

@interface NSTabViewItem (MXE) - (void)_fill; @end
@interface NSTabView (MXE) - (void)_changed:(NSTabViewItem *)i view:(NSView *)old; @end
@implementation NSTabViewItem { @public id _identifier; NSString *_label; NSView *_view; NSTabView *_owner; }
- (id)initWithIdentifier:(id)i { if ((self = [super init])) { _identifier = [i retain]; _label = @""; } return self; } - (id)init { return [self initWithIdentifier:nil]; } - (void)dealloc { [_identifier release]; [_label release]; [_view release]; [super dealloc]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [self initWithIdentifier:[c decodeObjectForKey:@"NSIdentifier"]])) { NSString *l = [c decodeObjectForKey:@"NSLabel"]; if (l) _label = [l copy]; _view = [[c decodeObjectForKey:@"NSView"] retain]; } return self; } - (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_label forKey:@"NSLabel"]; }
KEEP(id, identifier, setIdentifier, _identifier) PLAIN(NSTabView *, tabView, _setOwner, _owner)
// The page may come after the tab was chosen, that of a controller when it is first seen.
- (void)_fill { if (!_view && [self viewController]) _view = [[[self viewController] view] retain]; }
- (NSView *)view { return _view; } - (void)setView:(NSView *)v { if (v == _view) return; NSView *old = _view; _view = [v retain]; [_owner _changed:self view:old]; [old release]; }
KEEP(NSString *, label, setLabel, _label) - (void)_pass:(NSString *)k { [_owner _changed:self view:_view]; }
@end
@interface MXETabs : NSControl
@end
@implementation MXETabs
- (int)_part { return KIND_TABS; } - (NSString *)_startText { NSMutableArray *a = [NSMutableArray array]; for (NSTabViewItem *i in [(NSTabView *)[self superview] tabViewItems]) [a addObject:[i label]]; return [a componentsJoinedByString:@"|"]; }
- (void)_show { NSTabView *t = (NSTabView *)[self superview]; NSTabViewItem *i = [t selectedTabViewItem]; if (i) control_set(self, SET_STATE, (int64_t)[[t tabViewItems] indexOfObjectIdenticalTo:i]); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] == ACTION_CHANGE) [(NSTabView *)[self superview] selectTabViewItemAtIndex:e->v[1]]; }
@end
// Kinds 4 to 6 have no tabs: the program switches the views itself.
@implementation NSTabView { NSMutableArray *_items; NSTabViewItem *_chosen; MXETabs *_bar; __weak id _delegate; NSUInteger _type; }
#define TABS (_type < 4 ? 32 : 0)
- (NSUInteger)tabViewType { return _type; }
- (void)setTabViewType:(NSUInteger)t { _type = t; [_bar setHidden:!TABS]; [[_chosen view] setFrame:[self contentRect]]; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _items = [[NSMutableArray alloc] init]; _bar = [[MXETabs alloc] initWithFrame:NSMakeRect(0, r.size.height - 32, r.size.width, 32)]; [_bar setAutoresizingMask:NSViewWidthSizable | NSViewMinYMargin]; [self addSubview:_bar]; } return self; } - (void)dealloc { for (NSTabViewItem *i in _items) [i _setOwner:nil]; [_items release]; [_bar release]; [super dealloc]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { for (NSView *v in [self subviews]) if (v != _bar) [v removeFromSuperview]; [self setTabViewType:(NSUInteger)[c decodeIntegerForKey:@"NSTvFlags"] & 7]; for (NSTabViewItem *i in [c decodeObjectForKey:@"NSTabViewItems"]) { [_items addObject:i]; [i _setOwner:self]; } NSTabViewItem *i = [c decodeObjectForKey:@"NSSelectedTabViewItem"]; [self selectTabViewItem:i ? i : [_items firstObject]]; } return self; }
PLAIN(id, delegate, setDelegate, _delegate) - (NSArray *)tabViewItems { return [NSArray arrayWithArray:_items]; } - (void)setTabViewItems:(NSArray *)a { for (NSTabViewItem *i in _items) [i _setOwner:nil]; [_items setArray:a]; for (NSTabViewItem *i in a) [i _setOwner:self]; control_text(_bar, TEXT_TEXT, [_bar _startText]); [self selectTabViewItem:[a firstObject]]; } - (NSTabViewItem *)selectedTabViewItem { return _chosen; } - (NSInteger)numberOfTabViewItems { return (NSInteger)[_items count]; }
- (NSRect)contentRect { return NSMakeRect(0, 0, _frame.size.width, fmax(0, _frame.size.height - TABS)); } - (NSSize)minimumSize { return NSMakeSize(0, TABS); }
- (void)addTabViewItem:(NSTabViewItem *)i { [_items addObject:i]; [i _setOwner:self]; control_text(_bar, TEXT_TEXT, [_bar _startText]); if (!_chosen) [self selectTabViewItem:i]; } - (void)selectTabViewItemAtIndex:(NSInteger)n { if (n >= 0 && n < (NSInteger)[_items count]) [self selectTabViewItem:[_items objectAtIndex:(NSUInteger)n]]; }
- (NSInteger)indexOfTabViewItem:(NSTabViewItem *)i { NSUInteger n = [_items indexOfObjectIdenticalTo:i]; return (NSInteger)n; }
- (NSInteger)indexOfTabViewItemWithIdentifier:(id)k { for (NSUInteger n = 0; n < [_items count]; n++) if ([((NSTabViewItem *)[_items objectAtIndex:n])->_identifier isEqual:k]) return (NSInteger)n; return NSNotFound; }
- (NSTabViewItem *)tabViewItemAtIndex:(NSInteger)n { return [_items objectAtIndex:(NSUInteger)n]; }
- (void)selectTabViewItemWithIdentifier:(id)k { NSInteger n = [self indexOfTabViewItemWithIdentifier:k]; if (n != NSNotFound) [self selectTabViewItemAtIndex:n]; }
- (void)insertTabViewItem:(NSTabViewItem *)i atIndex:(NSInteger)n { [_items insertObject:i atIndex:(NSUInteger)n]; [i _setOwner:self]; control_text(_bar, TEXT_TEXT, [_bar _startText]); if (_chosen) [_bar _show]; else [self selectTabViewItem:i]; }
- (void)removeTabViewItem:(NSTabViewItem *)i {
  NSUInteger n = [_items indexOfObjectIdenticalTo:i]; if (n == NSNotFound) return; [[i retain] autorelease]; [i _setOwner:nil]; [_items removeObjectAtIndex:n]; control_text(_bar, TEXT_TEXT, [_bar _startText]);
  if (i != _chosen) { [_bar _show]; return; } [[i view] removeFromSuperview]; _chosen = nil; if ([_items count]) [self selectTabViewItem:[_items objectAtIndex:MIN(n, [_items count] - 1)]];
}
- (void)_place:(NSView *)v { if (!v) return; [v setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [v setFrame:[self contentRect]]; [self addSubview:v]; }
- (void)_changed:(NSTabViewItem *)i view:(NSView *)old { control_text(_bar, TEXT_TEXT, [_bar _startText]); [_bar _show]; if (i != _chosen || old == i->_view) return; [old removeFromSuperview]; [self _place:i->_view]; }
- (void)selectTabViewItem:(NSTabViewItem *)i { if (!i || i == _chosen) return; [[_chosen view] removeFromSuperview]; _chosen = i; [i _fill]; [self _place:i->_view]; [_bar _show]; if ([_delegate respondsToSelector:@selector(tabView:didSelectTabViewItem:)]) [_delegate performSelector:@selector(tabView:didSelectTabViewItem:) withObject:self withObject:i]; }
@end
@implementation NSTabView (NSTabPlaces)
// The bar shows the tabs with the same width.
- (NSTabViewItem *)tabViewItemAtPoint:(NSPoint)p {
  const NSRect c = [self contentRect];
  const NSUInteger n = [[self tabViewItems] count];
  const CGFloat w = [self bounds].size.width;
  if (!n || p.y < NSMaxY(c) || p.y >= [self bounds].size.height || p.x < 0 || p.x >= w) return nil;
  return [[self tabViewItems] objectAtIndex:MIN(n - 1, (NSUInteger)(p.x * n / w))];
}
@end
@implementation NSTabViewItem (NSLabels)
- (NSSize)sizeOfLabel:(BOOL)cut { return [[self label] sizeWithAttributes:[NSDictionary dictionaryWithObject:[NSFont systemFontOfSize:13] forKey:NSFontAttributeName]]; }
- (void)drawLabel:(BOOL)cut inRect:(NSRect)r { [[self label] drawInRect:r withAttributes:[NSDictionary dictionaryWithObjectsAndKeys:[NSFont systemFontOfSize:13], NSFontAttributeName, [NSColor controlTextColor], NSForegroundColorAttributeName, nil]]; }
@end
