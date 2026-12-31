// The cell of a popup button with a menu of its own. Chromium opens its lists
// with one that belongs to no button.
#import "view.h"

@interface NSPopUpButtonCell (Pick)
- (NSMenuItem *)_pick; - (void)_setPick:(NSMenuItem *)i;
@end
@implementation NSPopUpButtonCell (NSChoosing)
@dynamic pullsDown;
// The button has the menu if there is one.
- (NSPopUpButton *)_list { id v = [self controlView]; return [v isKindOfClass:[NSPopUpButton class]] && [v cell] == self ? v : nil; }
- (NSMenu *)_choices { NSPopUpButton *b = [self _list]; if (b) return [b menu]; if (![self menu]) [self setMenu:[[[NSMenu alloc] init] autorelease]]; return [self menu]; }
- (BOOL)autoenablesItems { return [[self _choices] autoenablesItems]; }
- (void)setAutoenablesItems:(BOOL)y { [[self _choices] setAutoenablesItems:y]; }
- (NSInteger)numberOfItems { return [[self _choices] numberOfItems]; }
- (NSArray *)itemArray { return [[self _choices] itemArray]; } - (NSArray *)itemTitles { return [[self itemArray] valueForKey:@"title"]; }
- (NSMenuItem *)itemAtIndex:(NSInteger)i { return i >= 0 && i < [self numberOfItems] ? [[self _choices] itemAtIndex:i] : nil; }
- (NSString *)itemTitleAtIndex:(NSInteger)i { return [[self itemAtIndex:i] title]; }
- (NSMenuItem *)itemWithTitle:(NSString *)t { return [[self _choices] itemWithTitle:t]; } - (NSMenuItem *)lastItem { return [[self itemArray] lastObject]; }
- (NSInteger)indexOfItem:(NSMenuItem *)i { return [[self _choices] indexOfItem:i]; } - (NSInteger)indexOfItemWithTitle:(NSString *)t { return [[self _choices] indexOfItemWithTitle:t]; }
- (NSInteger)indexOfItemWithTag:(NSInteger)t { return [[self _choices] indexOfItemWithTag:t]; } - (NSInteger)indexOfItemWithRepresentedObject:(id)o { return [[self _choices] indexOfItemWithRepresentedObject:o]; }

- (void)addItemWithTitle:(NSString *)t { [self insertItemWithTitle:t atIndex:[self numberOfItems]]; } - (void)addItemsWithTitles:(NSArray *)a { for (NSString *t in a) [self addItemWithTitle:t]; }
- (void)insertItemWithTitle:(NSString *)t atIndex:(NSInteger)i { if ([self _list]) [[self _list] insertItemWithTitle:t atIndex:i]; else [[self _choices] insertItemWithTitle:t action:NULL keyEquivalent:@"" atIndex:i]; }
- (void)removeItemAtIndex:(NSInteger)i { if ([self _list]) [[self _list] removeItemAtIndex:i]; else { if ([self itemAtIndex:i] == [self _pick]) [self _setPick:nil]; [[self _choices] removeItemAtIndex:i]; } }
- (void)removeItemWithTitle:(NSString *)t { NSInteger i = [self indexOfItemWithTitle:t]; if (i >= 0) [self removeItemAtIndex:i]; }
- (void)removeAllItems { while ([self numberOfItems]) [self removeItemAtIndex:0]; }

- (NSInteger)indexOfSelectedItem { if ([self _list]) return [[self _list] indexOfSelectedItem]; return [self _pick] ? [self indexOfItem:[self _pick]] : -1; }
- (NSMenuItem *)selectedItem { return [self itemAtIndex:[self indexOfSelectedItem]]; } - (NSString *)titleOfSelectedItem { return [[self selectedItem] title]; }
- (void)selectItemAtIndex:(NSInteger)i { if ([self _list]) [[self _list] selectItemAtIndex:i]; else [self _setPick:[self itemAtIndex:i]]; }
- (void)selectItem:(NSMenuItem *)i { [self selectItemAtIndex:i ? [self indexOfItem:i] : -1]; } - (void)selectItemWithTitle:(NSString *)t { [self selectItemAtIndex:[self indexOfItemWithTitle:t]]; }
- (BOOL)selectItemWithTag:(NSInteger)t { NSInteger i = [self indexOfItemWithTag:t]; if (i >= 0) [self selectItemAtIndex:i]; return i >= 0; }
- (void)synchronizeTitleAndSelectedItem { if (![self _list] && ![self selectedItem] && ![self pullsDown]) [self selectItemAtIndex:0]; }

- (void)attachPopUpWithFrame:(NSRect)r inView:(NSView *)v { } - (void)dismissPopUp { }
// The popup protocol takes the upper left corner in window coordinates.
- (NSPoint)_popupOriginForFrame:(NSRect)frame inView:(NSView *)view {
  NSRect r = [view convertRect:frame toView:nil];
  switch (self.preferredEdge) {
    case NSMinXEdge: return NSMakePoint(NSMinX(r) - [self _choices].size.width, NSMaxY(r));
    case NSMaxXEdge: return NSMakePoint(NSMaxX(r), NSMaxY(r));
    case NSMaxYEdge: return NSMakePoint(NSMinX(r), NSMaxY(r) + [self _choices].size.height);
    default: return NSMakePoint(NSMinX(r), NSMinY(r));
  }
}
- (void)performClickWithFrame:(NSRect)r inView:(NSView *)v {
  if ([self _list]) { [[self _list] performClick:nil]; return; }
  NSWindow *w = [v window];
  if (!w || ![self isEnabled] || ![self numberOfItems]) return;
  [[self retain] autorelease];
  // The choice shows its mark while the menu is open.
  NSMenuItem *old = [self pullsDown] ? nil : [[[self selectedItem] retain] autorelease]; const NSInteger state = [old state];
  [old setState:NSControlStateValueOn];
  popup_wait([self _choices], w, [self _popupOriginForFrame:r inView:v]);
  [old setState:state];
}
@end
