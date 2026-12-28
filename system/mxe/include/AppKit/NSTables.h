/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSLayouts.h>
NS_ASSUME_NONNULL_BEGIN
@class NSTableView, NSOutlineView;
@interface NSTableHeaderCell : NSTextFieldCell
@end
@interface NSTableHeaderView : NSView
@property (assign, nullable) NSTableView *tableView;
@end
@class NSImageView;
@interface NSTableCellView : NSView
@property (assign, nullable) IBOutlet NSTextField *textField;
@property (assign, nullable) IBOutlet NSImageView *imageView;
@property (strong, nullable) id objectValue;
@property NSInteger backgroundStyle, rowSizeStyle;
@end
@interface NSTableRowView : NSView
@property (getter=isSelected) BOOL selected;
@property (getter=isEmphasized) BOOL emphasized;
@property (getter=isGroupRowStyle) BOOL groupRowStyle;
@property NSInteger selectionHighlightStyle;
@property (readonly) NSInteger interiorBackgroundStyle, numberOfColumns;
@property (copy, nullable) NSColor *backgroundColor;
- (void)drawBackgroundInRect:(NSRect)r; - (void)drawSelectionInRect:(NSRect)r; - (void)drawSeparatorInRect:(NSRect)r;
- (nullable NSView *)viewAtColumn:(NSInteger)c;
@end
typedef NS_OPTIONS(NSUInteger, NSTableColumnResizingOptions) { NSTableColumnNoResizing, NSTableColumnAutoresizingMask, NSTableColumnUserResizingMask };
@interface NSTableColumn : NSObject <NSCoding>
- (instancetype)initWithIdentifier:(NSString *)i;
@property (copy) NSString *identifier;
@property (assign, nullable) NSTableView *tableView;
@property CGFloat width, minWidth, maxWidth;
@property (copy) NSString *title;
@property (strong) NSTableHeaderCell *headerCell;
@property (strong) id dataCell;
@property (getter=isEditable) BOOL editable;
@property (getter=isHidden) BOOL hidden;
@property (copy, nullable) NSSortDescriptor *sortDescriptorPrototype;
@property (copy, nullable) NSString *headerToolTip;
@property NSTableColumnResizingOptions resizingMask;
@end

typedef NS_OPTIONS(NSUInteger, NSTableViewAnimationOptions) { NSTableViewAnimationEffectNone = 0, NSTableViewAnimationEffectFade = 1, NSTableViewAnimationEffectGap = 2, NSTableViewAnimationSlideUp = 0x10, NSTableViewAnimationSlideDown = 0x20, NSTableViewAnimationSlideLeft = 0x30, NSTableViewAnimationSlideRight = 0x40 };
typedef NS_ENUM(NSUInteger, NSTableViewColumnAutoresizingStyle) { NSTableViewNoColumnAutoresizing, NSTableViewUniformColumnAutoresizingStyle, NSTableViewSequentialColumnAutoresizingStyle, NSTableViewReverseSequentialColumnAutoresizingStyle, NSTableViewLastColumnOnlyAutoresizingStyle, NSTableViewFirstColumnOnlyAutoresizingStyle };
typedef NS_ENUM(NSUInteger, NSTableViewDropOperation) { NSTableViewDropOn, NSTableViewDropAbove };
@protocol NSTableViewDataSource <NSObject>
@optional
- (NSInteger)numberOfRowsInTableView:(NSTableView *)t;
- (nullable id)tableView:(NSTableView *)t objectValueForTableColumn:(nullable NSTableColumn *)c row:(NSInteger)r;
- (void)tableView:(NSTableView *)t setObjectValue:(nullable id)v forTableColumn:(nullable NSTableColumn *)c row:(NSInteger)r;
- (void)tableView:(NSTableView *)t sortDescriptorsDidChange:(NSArray<NSSortDescriptor *> *)o;
@end
@protocol NSTableViewDelegate <NSObject>
@optional
- (nullable NSView *)tableView:(NSTableView *)t viewForTableColumn:(nullable NSTableColumn *)c row:(NSInteger)r;
- (BOOL)tableView:(NSTableView *)t shouldSelectRow:(NSInteger)r;
- (BOOL)tableView:(NSTableView *)t shouldEditTableColumn:(nullable NSTableColumn *)c row:(NSInteger)r;
- (BOOL)selectionShouldChangeInTableView:(NSTableView *)t;
- (CGFloat)tableView:(NSTableView *)t heightOfRow:(NSInteger)r; - (BOOL)tableView:(NSTableView *)t isGroupRow:(NSInteger)r; - (nullable NSTableRowView *)tableView:(NSTableView *)t rowViewForRow:(NSInteger)r;
- (void)tableViewSelectionDidChange:(NSNotification *)n;
@end
@interface NSTableView : NSControl
- (NSRect)rectOfColumn:(NSInteger)c; - (NSRect)frameOfCellAtColumn:(NSInteger)c row:(NSInteger)r;
@property (assign, nullable) id<NSTableViewDataSource> dataSource;
@property (assign, nullable) id<NSTableViewDelegate> delegate;
@property (readonly, copy) NSArray<NSTableColumn *> *tableColumns;
@property (readonly) NSInteger numberOfRows, numberOfColumns, numberOfSelectedRows, selectedRow, clickedRow, clickedColumn, editedRow, editedColumn;
@property (readonly, copy) NSIndexSet *selectedRowIndexes;
@property (nullable) SEL doubleAction;
@property (strong, nullable) NSTableHeaderView *headerView;
@property (strong, nullable) NSView *cornerView;
@property (copy) NSArray<NSSortDescriptor *> *sortDescriptors;
@property CGFloat rowHeight;
@property NSSize intercellSpacing;
@property BOOL verticalMotionCanBeginDrag;
@property BOOL allowsMultipleSelection, allowsEmptySelection, allowsColumnReordering, allowsColumnResizing, allowsColumnSelection, allowsTypeSelect, usesAlternatingRowBackgroundColors, floatsGroupRows;
@property NSTableViewColumnAutoresizingStyle columnAutoresizingStyle;
@property NSUInteger gridStyleMask;
@property NSInteger selectionHighlightStyle, rowSizeStyle, style;
@property (copy, nullable) NSColor *backgroundColor, *gridColor;
@property (copy, nullable) NSString *autosaveName;
@property BOOL autosaveTableColumns;
- (void)addTableColumn:(NSTableColumn *)c; - (void)removeTableColumn:(NSTableColumn *)c; - (NSInteger)columnWithIdentifier:(NSString *)i; - (nullable NSTableColumn *)tableColumnWithIdentifier:(NSString *)i;
- (void)reloadData; - (void)noteNumberOfRowsChanged; - (void)noteHeightOfRowsWithIndexesChanged:(NSIndexSet *)s; - (void)reloadDataForRowIndexes:(NSIndexSet *)r columnIndexes:(NSIndexSet *)c;
- (void)beginUpdates; - (void)endUpdates; - (void)insertRowsAtIndexes:(NSIndexSet *)s withAnimation:(NSTableViewAnimationOptions)a; - (void)removeRowsAtIndexes:(NSIndexSet *)s withAnimation:(NSTableViewAnimationOptions)a; - (void)moveRowAtIndex:(NSInteger)a toIndex:(NSInteger)b;
- (void)selectRowIndexes:(NSIndexSet *)s byExtendingSelection:(BOOL)y; - (void)selectAll:(nullable id)s; - (void)deselectAll:(nullable id)s; - (void)deselectRow:(NSInteger)r; - (BOOL)isRowSelected:(NSInteger)r;
- (void)scrollRowToVisible:(NSInteger)r; - (void)scrollColumnToVisible:(NSInteger)c; - (void)sizeLastColumnToFit; - (void)sizeToFit; - (void)tile;
- (NSRect)rectOfRow:(NSInteger)r; - (NSRange)rowsInRect:(NSRect)r; - (NSInteger)rowAtPoint:(NSPoint)p; - (NSInteger)columnAtPoint:(NSPoint)p;
- (nullable __kindof NSView *)makeViewWithIdentifier:(NSString *)i owner:(nullable id)o; - (void)registerNib:(nullable NSNib *)n forIdentifier:(NSString *)i;
- (nullable __kindof NSView *)viewAtColumn:(NSInteger)c row:(NSInteger)r makeIfNecessary:(BOOL)y; - (nullable __kindof NSTableRowView *)rowViewAtRow:(NSInteger)r makeIfNecessary:(BOOL)y; - (NSInteger)rowForView:(NSView *)v; - (NSInteger)columnForView:(NSView *)v;
- (void)editColumn:(NSInteger)c row:(NSInteger)r withEvent:(nullable NSEvent *)e select:(BOOL)y;
@end
APPKIT_EXTERN NSNotificationName const NSTableViewSelectionDidChangeNotification, NSTableViewColumnDidMoveNotification, NSTableViewColumnDidResizeNotification;

@protocol NSOutlineViewDataSource <NSObject>
@optional
- (NSInteger)outlineView:(NSOutlineView *)o numberOfChildrenOfItem:(nullable id)i;
- (id)outlineView:(NSOutlineView *)o child:(NSInteger)n ofItem:(nullable id)i;
- (BOOL)outlineView:(NSOutlineView *)o isItemExpandable:(id)i;
- (nullable id)outlineView:(NSOutlineView *)o objectValueForTableColumn:(nullable NSTableColumn *)c byItem:(nullable id)i;
- (void)outlineView:(NSOutlineView *)o setObjectValue:(nullable id)v forTableColumn:(nullable NSTableColumn *)c byItem:(nullable id)i;
- (void)outlineView:(NSOutlineView *)o sortDescriptorsDidChange:(NSArray<NSSortDescriptor *> *)d;
@end
@protocol NSOutlineViewDelegate <NSObject>
@optional
- (CGFloat)outlineView:(NSOutlineView *)o heightOfRowByItem:(id)i; - (BOOL)outlineView:(NSOutlineView *)o isGroupItem:(id)i; - (nullable NSTableRowView *)outlineView:(NSOutlineView *)o rowViewForItem:(id)i;
- (nullable NSView *)outlineView:(NSOutlineView *)o viewForTableColumn:(nullable NSTableColumn *)c item:(id)i;
- (BOOL)outlineView:(NSOutlineView *)o shouldSelectItem:(id)i; - (BOOL)outlineView:(NSOutlineView *)o shouldExpandItem:(id)i; - (BOOL)outlineView:(NSOutlineView *)o shouldCollapseItem:(id)i; - (BOOL)outlineView:(NSOutlineView *)o shouldEditTableColumn:(nullable NSTableColumn *)c item:(id)i;
- (void)outlineViewSelectionDidChange:(NSNotification *)n; - (void)outlineViewItemDidExpand:(NSNotification *)n; - (void)outlineViewItemDidCollapse:(NSNotification *)n;
@end
@interface NSOutlineView : NSTableView
@property (assign, nullable) id<NSOutlineViewDataSource> dataSource;
@property (assign, nullable) id<NSOutlineViewDelegate> delegate;
@property (assign, nullable) NSTableColumn *outlineTableColumn;
@property CGFloat indentationPerLevel;
@property BOOL autoresizesOutlineColumn, autosaveExpandedItems, indentationMarkerFollowsCell;
- (void)expandItem:(nullable id)i; - (void)expandItem:(nullable id)i expandChildren:(BOOL)y; - (void)collapseItem:(nullable id)i; - (void)collapseItem:(nullable id)i collapseChildren:(BOOL)y;
- (BOOL)isItemExpanded:(nullable id)i; - (BOOL)isExpandable:(nullable id)i; - (nullable id)itemAtRow:(NSInteger)r; - (NSInteger)rowForItem:(nullable id)i; - (NSInteger)levelForRow:(NSInteger)r; - (NSInteger)levelForItem:(nullable id)i; - (nullable id)parentForItem:(nullable id)i; - (NSInteger)childIndexForItem:(id)i;
- (NSInteger)numberOfChildrenOfItem:(nullable id)i; - (nullable id)child:(NSInteger)n ofItem:(nullable id)i; - (void)reloadItem:(nullable id)i; - (void)reloadItem:(nullable id)i reloadChildren:(BOOL)y;
- (void)insertItemsAtIndexes:(NSIndexSet *)s inParent:(nullable id)p withAnimation:(NSTableViewAnimationOptions)a; - (void)removeItemsAtIndexes:(NSIndexSet *)s inParent:(nullable id)p withAnimation:(NSTableViewAnimationOptions)a; - (void)moveItemAtIndex:(NSInteger)a inParent:(nullable id)p toIndex:(NSInteger)b inParent:(nullable id)q;
@end
APPKIT_EXTERN NSNotificationName const NSOutlineViewSelectionDidChangeNotification, NSOutlineViewItemWillExpandNotification, NSOutlineViewItemDidExpandNotification, NSOutlineViewItemWillCollapseNotification, NSOutlineViewItemDidCollapseNotification;
NS_ASSUME_NONNULL_END
