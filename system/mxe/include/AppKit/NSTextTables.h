/* Part of the macOS interface that MXE provides. Written from the public
   documentation. Tables within text. */
#pragma once
#import <AppKit/NSDrawing.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSUInteger, NSTextBlockValueType) { NSTextBlockAbsoluteValueType, NSTextBlockPercentageValueType };
typedef NS_ENUM(NSUInteger, NSTextBlockDimension) { NSTextBlockWidth, NSTextBlockMinimumWidth, NSTextBlockMaximumWidth, NSTextBlockHeight = 4, NSTextBlockMinimumHeight, NSTextBlockMaximumHeight };
typedef NS_ENUM(NSInteger, NSTextBlockLayer) { NSTextBlockPadding = -1, NSTextBlockBorder, NSTextBlockMargin };
typedef NS_ENUM(NSUInteger, NSTextBlockVerticalAlignment) { NSTextBlockTopAlignment, NSTextBlockMiddleAlignment, NSTextBlockBottomAlignment, NSTextBlockBaselineAlignment };
typedef NS_ENUM(NSUInteger, NSTextTableLayoutAlgorithm) { NSTextTableAutomaticLayoutAlgorithm, NSTextTableFixedLayoutAlgorithm };

@interface NSTextBlock : NSObject <NSCopying> {
@public
    CGFloat _sizes[7], _edges[3][4];
    unsigned char _sizeTypes[7], _edgeTypes[3][4];
    NSColor *_back, *_borders[4];
    NSTextBlockVerticalAlignment _vertical;
}
- (void)setValue:(CGFloat)v type:(NSTextBlockValueType)t forDimension:(NSTextBlockDimension)d;
- (CGFloat)valueForDimension:(NSTextBlockDimension)d;
- (NSTextBlockValueType)valueTypeForDimension:(NSTextBlockDimension)d;
- (void)setContentWidth:(CGFloat)v type:(NSTextBlockValueType)t;
@property (readonly) CGFloat contentWidth;
@property (readonly) NSTextBlockValueType contentWidthValueType;
- (void)setWidth:(CGFloat)v type:(NSTextBlockValueType)t forLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e;
- (void)setWidth:(CGFloat)v type:(NSTextBlockValueType)t forLayer:(NSTextBlockLayer)l;
- (CGFloat)widthForLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e;
- (NSTextBlockValueType)widthValueTypeForLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e;
@property NSTextBlockVerticalAlignment verticalAlignment;
@property (nullable, copy) NSColor *backgroundColor;
- (void)setBorderColor:(nullable NSColor *)c forEdge:(NSRectEdge)e;
- (void)setBorderColor:(nullable NSColor *)c;
- (nullable NSColor *)borderColorForEdge:(NSRectEdge)e;
@end
@interface NSTextTable : NSTextBlock
@property NSUInteger numberOfColumns;
@property NSTextTableLayoutAlgorithm layoutAlgorithm;
@property BOOL collapsesBorders, hidesEmptyCells;
@end
@interface NSTextTableBlock : NSTextBlock
- (instancetype)initWithTable:(NSTextTable *)t startingRow:(NSInteger)r rowSpan:(NSInteger)rs startingColumn:(NSInteger)c columnSpan:(NSInteger)cs;
@property (readonly, strong) NSTextTable *table;
@property (readonly) NSInteger startingRow, rowSpan, startingColumn, columnSpan;
@end
@interface NSParagraphStyle (NSTextBlocks)
@property (readonly, copy) NSArray *textBlocks;
@end
@interface NSMutableParagraphStyle (NSTextBlocks)
- (void)setTextBlocks:(nullable NSArray *)a;
@end
NS_ASSUME_NONNULL_END
