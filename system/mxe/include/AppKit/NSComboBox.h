/* Part of the macOS interface that MXE provides. Written from the documentation. */
#pragma once
#import <AppKit/NSControls.h>
#import <AppKit/NSNibs.h>
NS_ASSUME_NONNULL_BEGIN
// A text field with a list of proposals.
@interface NSComboBox : NSTextField
@property NSInteger numberOfVisibleItems;
@property BOOL completes, usesDataSource;
@property (assign, nullable) id dataSource;
@property (readonly) NSInteger numberOfItems;
@property (readonly, copy) NSArray *objectValues;
- (void)addItemWithObjectValue:(id)o;
- (void)addItemsWithObjectValues:(NSArray *)a;
- (void)removeAllItems;
- (id)itemObjectValueAtIndex:(NSInteger)i;
- (void)selectItemAtIndex:(NSInteger)i;
- (void)reloadData;
@property (readonly) NSInteger indexOfSelectedItem;
- (void)selectItemWithObjectValue:(nullable id)o;
@end

@interface NSComboBoxCell : NSTextFieldCell
@property (getter=isButtonBordered) BOOL buttonBordered;
@property BOOL hasVerticalScroller;
@property CGFloat itemHeight;
@property NSInteger numberOfVisibleItems;
@property BOOL completes, usesDataSource;
@property (assign, nullable) id dataSource;
@property (readonly) NSInteger numberOfItems;
@property (readonly, copy) NSArray *objectValues;
- (void)addItemWithObjectValue:(id)o;
- (void)addItemsWithObjectValues:(NSArray *)a;
- (void)removeAllItems;
- (id)itemObjectValueAtIndex:(NSInteger)i;
- (void)selectItemAtIndex:(NSInteger)i;
- (void)reloadData;
- (void)insertItemWithObjectValue:(id)o atIndex:(NSInteger)i;
- (void)removeItemWithObjectValue:(id)o;
- (void)removeItemAtIndex:(NSInteger)i;
@end
NS_ASSUME_NONNULL_END
