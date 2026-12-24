// The cell of a text field with proposals, for tables.
#import "view.h"
@interface NSComboBoxCell : NSTextFieldCell
@property (getter=isButtonBordered) BOOL buttonBordered;
@property BOOL completes, usesDataSource, hasVerticalScroller;
@property NSInteger numberOfVisibleItems;
@property CGFloat itemHeight;
@property (assign) id dataSource;
@end
@implementation NSComboBoxCell { NSMutableArray *_list; }
- (NSMutableArray *)_all { if (!_list) _list = [[NSMutableArray alloc] init]; return _list; }
- (void)dealloc { [_list release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSComboBoxCell *c = [super copyWithZone:z]; c->_list = [[NSMutableArray alloc] initWithArray:[self _all]]; return c; }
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
