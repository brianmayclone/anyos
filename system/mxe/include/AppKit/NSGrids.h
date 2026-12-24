/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSLayouts.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSGridCellPlacement) {
    NSGridCellPlacementInherited, NSGridCellPlacementNone, NSGridCellPlacementLeading, NSGridCellPlacementTop = NSGridCellPlacementLeading,
    NSGridCellPlacementTrailing, NSGridCellPlacementBottom = NSGridCellPlacementTrailing, NSGridCellPlacementCenter, NSGridCellPlacementFill
};
typedef NS_ENUM(NSInteger, NSGridRowAlignment) { NSGridRowAlignmentInherited, NSGridRowAlignmentNone, NSGridRowAlignmentFirstBaseline, NSGridRowAlignmentLastBaseline };
APPKIT_EXTERN const CGFloat NSGridViewSizeForContent;
@class NSGridView, NSGridRow, NSGridColumn, NSGridCell;
@interface NSGridRow : NSObject
@property (readonly, assign, nullable) NSGridView *gridView;
@property (readonly) NSInteger numberOfCells;
- (NSGridCell *)cellAtIndex:(NSInteger)i;
@property NSGridCellPlacement yPlacement;
@property NSGridRowAlignment rowAlignment;
@property CGFloat height, topPadding, bottomPadding;
@property (getter=isHidden) BOOL hidden;
- (void)mergeCellsInRange:(NSRange)r;
@end
@interface NSGridColumn : NSObject
@property (readonly, assign, nullable) NSGridView *gridView;
@property (readonly) NSInteger numberOfCells;
- (NSGridCell *)cellAtIndex:(NSInteger)i;
@property NSGridCellPlacement xPlacement;
@property CGFloat width, leadingPadding, trailingPadding;
@property (getter=isHidden) BOOL hidden;
- (void)mergeCellsInRange:(NSRange)r;
@end
@interface NSGridCell : NSObject
@property (nullable, strong) NSView *contentView;
@property (class, readonly, strong) NSView *emptyContentView;
@property (readonly, assign, nullable) NSGridRow *row;
@property (readonly, assign, nullable) NSGridColumn *column;
@property NSGridCellPlacement xPlacement, yPlacement;
@property NSGridRowAlignment rowAlignment;
@property (copy) NSArray<NSLayoutConstraint *> *customPlacementConstraints;
@end
@interface NSGridView : NSView
+ (instancetype)gridViewWithNumberOfColumns:(NSInteger)c rows:(NSInteger)r;
+ (instancetype)gridViewWithViews:(NSArray<NSArray<NSView *> *> *)a;
@property (readonly) NSInteger numberOfRows, numberOfColumns;
- (NSGridRow *)rowAtIndex:(NSInteger)i; - (NSInteger)indexOfRow:(NSGridRow *)r;
- (NSGridColumn *)columnAtIndex:(NSInteger)i; - (NSInteger)indexOfColumn:(NSGridColumn *)c;
- (NSGridCell *)cellAtColumnIndex:(NSInteger)c rowIndex:(NSInteger)r;
- (nullable NSGridCell *)cellForView:(NSView *)v;
- (NSGridRow *)addRowWithViews:(NSArray<NSView *> *)a; - (NSGridRow *)insertRowAtIndex:(NSInteger)i withViews:(NSArray<NSView *> *)a;
- (void)moveRowAtIndex:(NSInteger)a toIndex:(NSInteger)b; - (void)removeRowAtIndex:(NSInteger)i;
- (NSGridColumn *)addColumnWithViews:(NSArray<NSView *> *)a; - (NSGridColumn *)insertColumnAtIndex:(NSInteger)i withViews:(NSArray<NSView *> *)a;
- (void)moveColumnAtIndex:(NSInteger)a toIndex:(NSInteger)b; - (void)removeColumnAtIndex:(NSInteger)i;
@property NSGridCellPlacement xPlacement, yPlacement;
@property NSGridRowAlignment rowAlignment;
@property CGFloat rowSpacing, columnSpacing;
- (void)mergeCellsInHorizontalRange:(NSRange)h verticalRange:(NSRange)v;
@end
NS_ASSUME_NONNULL_END
