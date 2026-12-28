/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. Rows of the Touch Bar, which no computer with anyOS has. */
#pragma once
#import <AppKit/NSInput.h>
#import <AppKit/NSImages.h>
NS_ASSUME_NONNULL_BEGIN
@class NSScrubber, NSScrubberLayout;
typedef NS_ENUM(NSInteger, NSScrubberMode) { NSScrubberModeFixed, NSScrubberModeFree };
typedef NS_ENUM(NSInteger, NSScrubberAlignment) { NSScrubberAlignmentNone, NSScrubberAlignmentLeading, NSScrubberAlignmentTrailing, NSScrubberAlignmentCenter };
@interface NSScrubberSelectionStyle : NSObject <NSCoding>
@property (class, readonly, strong) NSScrubberSelectionStyle *outlineOverlayStyle, *roundedBackgroundStyle;
- (nullable __kindof NSView *)makeSelectionView;
@end
@interface NSScrubberArrangedView : NSView
@property (getter=isSelected) BOOL selected; @property (getter=isHighlighted) BOOL highlighted;
@end
@interface NSScrubberSelectionView : NSScrubberArrangedView
@end
@interface NSScrubberItemView : NSScrubberArrangedView
@end
@interface NSScrubberTextItemView : NSScrubberItemView
@property (readonly, strong) NSTextField *textField; @property (copy) NSString *title;
@end
@interface NSScrubberImageItemView : NSScrubberItemView
@property (readonly, strong) NSImageView *imageView; @property (strong) NSImage *image; @property NSImageAlignment imageAlignment;
@end
@interface NSScrubberLayout : NSObject <NSCoding>
@property (readonly, assign, nullable) NSScrubber *scrubber; @property (readonly) NSRect visibleRect; @property (readonly) NSSize scrubberContentSize;
- (void)invalidateLayout; - (void)prepareLayout;
@end
@interface NSScrubberFlowLayout : NSScrubberLayout
@property CGFloat itemSpacing; @property NSSize itemSize; - (void)invalidateLayoutForItemsAtIndexes:(NSIndexSet *)i;
@end
@interface NSScrubberProportionalLayout : NSScrubberLayout
@property NSInteger numberOfVisibleItems; - (instancetype)initWithNumberOfVisibleItems:(NSInteger)n;
@end
@protocol NSScrubberDataSource <NSObject>
- (NSInteger)numberOfItemsForScrubber:(NSScrubber *)s; - (__kindof NSScrubberItemView *)scrubber:(NSScrubber *)s viewForItemAtIndex:(NSInteger)i;
@end
@protocol NSScrubberDelegate <NSObject>
@optional
- (void)scrubber:(NSScrubber *)s didSelectItemAtIndex:(NSInteger)i; - (void)scrubber:(NSScrubber *)s didHighlightItemAtIndex:(NSInteger)i; - (void)didFinishInteractingWithScrubber:(NSScrubber *)s;
@end
@protocol NSScrubberFlowLayoutDelegate <NSScrubberDelegate>
@optional
- (NSSize)scrubber:(NSScrubber *)s layout:(NSScrubberFlowLayout *)l sizeForItemAtIndex:(NSInteger)i;
@end
@interface NSScrubber : NSView
@property (weak, nullable) id<NSScrubberDataSource> dataSource; @property (weak, nullable) id<NSScrubberDelegate> delegate; @property (strong) NSScrubberLayout *scrubberLayout;
@property (readonly) NSInteger numberOfItems, highlightedIndex; @property NSInteger selectedIndex; @property NSScrubberMode mode; @property NSScrubberAlignment itemAlignment;
@property (getter=isContinuous) BOOL continuous; @property BOOL floatsSelectionViews, showsArrowButtons, showsAdditionalContentIndicators;
@property (strong, nullable) NSScrubberSelectionStyle *selectionBackgroundStyle, *selectionOverlayStyle; @property (copy, nullable) NSColor *backgroundColor; @property (strong, nullable) NSView *backgroundView;
- (void)reloadData; - (void)performSequentialBatchUpdates:(void (^)(void))b; - (void)insertItemsAtIndexes:(NSIndexSet *)i; - (void)removeItemsAtIndexes:(NSIndexSet *)i; - (void)reloadItemsAtIndexes:(NSIndexSet *)i; - (void)moveItemAtIndex:(NSInteger)o toIndex:(NSInteger)n;
- (void)scrollItemAtIndex:(NSInteger)i toAlignment:(NSScrubberAlignment)a; - (nullable __kindof NSScrubberItemView *)itemViewForItemAtIndex:(NSInteger)i;
- (void)registerClass:(nullable Class)c forItemIdentifier:(NSString *)i; - (void)registerNib:(nullable NSNib *)n forItemIdentifier:(NSString *)i; - (nullable __kindof NSScrubberItemView *)makeItemWithIdentifier:(NSString *)i owner:(nullable id)o;
@end
@interface NSCandidateListTouchBarItem : NSTouchBarItem
@property (weak, nullable) id delegate, client; @property BOOL allowsCollapsing, allowsTextInputContextCandidates; @property (getter=isCollapsed) BOOL collapsed; @property (readonly, getter=isCandidateListVisible) BOOL candidateListVisible; @property (readonly, copy) NSArray *candidates;
- (void)updateWithInsertionPointVisibility:(BOOL)y; - (void)setCandidates:(NSArray *)c forSelectedRange:(NSRange)r inString:(nullable NSString *)s;
@end
NS_ASSUME_NONNULL_END
