// A text field with a list of proposals, and its cell.
#import "view.h"

// The list cannot be opened yet.
@implementation NSComboBox { NSMutableArray *_list; }
+ (Class)cellClass { return [NSComboBoxCell class]; }
- (NSMutableArray *)_all { if (!_list) _list = [[NSMutableArray alloc] init]; return _list; }
- (void)dealloc { [_list release]; [super dealloc]; }
- (void)addItemWithObjectValue:(id)o { [[self _all] addObject:o]; }
- (void)addItemsWithObjectValues:(NSArray *)a { [[self _all] addObjectsFromArray:a]; }
- (void)insertItemWithObjectValue:(id)o atIndex:(NSInteger)i { [[self _all] insertObject:o atIndex:(NSUInteger)i]; }
- (void)removeItemAtIndex:(NSInteger)i { [[self _all] removeObjectAtIndex:(NSUInteger)i]; }
- (void)removeAllItems { [[self _all] removeAllObjects]; }
- (NSInteger)numberOfItems { return (NSInteger)[[self _all] count]; }
- (NSArray *)objectValues { return [NSArray arrayWithArray:[self _all]]; }
- (id)itemObjectValueAtIndex:(NSInteger)i { return [[self _all] objectAtIndex:(NSUInteger)i]; }
- (void)selectItemAtIndex:(NSInteger)i { [self setObjectValue:[self itemObjectValueAtIndex:i]]; }
- (void)selectItemWithObjectValue:(id)o {
  NSUInteger i = [[self _all] indexOfObject:o];
  if (i != NSNotFound) [self selectItemAtIndex:(NSInteger)i];
}
- (NSInteger)indexOfSelectedItem {
  NSUInteger i = [[self _all] indexOfObject:[self stringValue]];
  return i == NSNotFound ? -1 : (NSInteger)i;
}
- (NSInteger)indexOfItemWithObjectValue:(id)o {
  NSUInteger i = [[self _all] indexOfObject:o];
  return i == NSNotFound ? NSNotFound : (NSInteger)i;
}
- (void)deselectItemAtIndex:(NSInteger)i { if (i >= 0 && i == [self indexOfSelectedItem]) [self setStringValue:@""]; }
- (void)reloadData {}
@end

@implementation NSComboBoxCell { NSMutableArray *_list; NSButtonCell *_arrow; }
- (NSMutableArray *)_all { if (!_list) _list = [[NSMutableArray alloc] init]; return _list; }
- (void)dealloc { [_list release]; [_arrow release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSComboBoxCell *c = [super copyWithZone:z]; c->_list = [[NSMutableArray alloc] initWithArray:[self _all]]; c->_arrow = nil; return c; }
// Qt asks for the part with the arrow by this name, to show it pressed.
- (NSButtonCell *)_buttonCell { if (!_arrow) _arrow = [[NSButtonCell alloc] init]; return _arrow; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
  control_paint(r, KIND_COMBO, 0, ([_arrow isHighlighted] ? LOOK_PRESSED : 0) | ([self isEnabled] ? 0 : LOOK_DISABLED), 0, NO);
  r.size.width = fmax(0, r.size.width - 24);
  [self drawInteriorWithFrame:r inView:v];
}
- (void)addItemWithObjectValue:(id)o { if (o) [[self _all] addObject:o]; }
- (void)addItemsWithObjectValues:(NSArray *)a { [[self _all] addObjectsFromArray:a]; }
- (void)insertItemWithObjectValue:(id)o atIndex:(NSInteger)i { [[self _all] insertObject:o atIndex:(NSUInteger)i]; }
- (void)removeItemWithObjectValue:(id)o { [[self _all] removeObject:o]; }
- (void)removeItemAtIndex:(NSInteger)i { [[self _all] removeObjectAtIndex:(NSUInteger)i]; }
- (void)removeAllItems { [[self _all] removeAllObjects]; }
- (NSInteger)numberOfItems { return (NSInteger)[[self _all] count]; }
- (NSArray *)objectValues { return [NSArray arrayWithArray:[self _all]]; }
- (id)itemObjectValueAtIndex:(NSInteger)i { return [[self _all] objectAtIndex:(NSUInteger)i]; }
- (void)selectItemAtIndex:(NSInteger)i { [self setObjectValue:[self itemObjectValueAtIndex:i]]; }
- (void)reloadData {}
@end
