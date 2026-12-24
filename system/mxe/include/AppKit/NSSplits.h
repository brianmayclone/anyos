/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSLayouts.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSSplitViewDividerStyle) { NSSplitViewDividerStyleThick = 1, NSSplitViewDividerStyleThin, NSSplitViewDividerStylePaneSplitter };
APPKIT_EXTERN NSNotificationName const NSSplitViewDidResizeSubviewsNotification, NSSplitViewWillResizeSubviewsNotification;
@class NSSplitView, NSSplitViewController;
@protocol NSSplitViewDelegate <NSObject>
@optional
- (CGFloat)splitView:(NSSplitView *)s constrainMinCoordinate:(CGFloat)c ofSubviewAt:(NSInteger)i;
- (CGFloat)splitView:(NSSplitView *)s constrainMaxCoordinate:(CGFloat)c ofSubviewAt:(NSInteger)i;
- (void)splitView:(NSSplitView *)s resizeSubviewsWithOldSize:(NSSize)o;
- (void)splitViewDidResizeSubviews:(NSNotification *)n;
@end
@interface NSSplitView : NSView
@property (assign, nullable) id<NSSplitViewDelegate> delegate;
@property (getter=isVertical) BOOL vertical;
@property (nonatomic) NSSplitViewDividerStyle dividerStyle;
@property (copy, nullable) NSString *autosaveName;
@property (nonatomic, retain, null_resettable) NSColor *dividerColor;
@property (readonly) CGFloat dividerThickness;
@property (readonly, copy) NSArray<NSView *> *arrangedSubviews;
- (void)addArrangedSubview:(NSView *)v;
- (void)insertArrangedSubview:(NSView *)v atIndex:(NSInteger)i;
- (void)removeArrangedSubview:(NSView *)v;
- (void)adjustSubviews;
- (BOOL)isSubviewCollapsed:(NSView *)v;
- (void)setPosition:(CGFloat)p ofDividerAtIndex:(NSInteger)i;
- (void)drawDividerInRect:(NSRect)r;
- (void)setHoldingPriority:(NSLayoutPriority)p forSubviewAtIndex:(NSInteger)i;
- (NSLayoutPriority)holdingPriorityForSubviewAtIndex:(NSInteger)i;
@end
typedef NS_ENUM(NSInteger, NSSplitViewItemBehavior) { NSSplitViewItemBehaviorDefault, NSSplitViewItemBehaviorSidebar, NSSplitViewItemBehaviorContentList };
APPKIT_EXTERN const CGFloat NSSplitViewItemUnspecifiedDimension;
@interface NSSplitViewItem : NSObject
+ (instancetype)splitViewItemWithViewController:(NSViewController *)c;
+ (instancetype)sidebarWithViewController:(NSViewController *)c;
+ (instancetype)contentListWithViewController:(NSViewController *)c;
@property (readonly) NSSplitViewItemBehavior behavior;
@property (strong) NSViewController *viewController;
@property (getter=isCollapsed) BOOL collapsed;
@property BOOL canCollapse, springLoaded;
@property CGFloat minimumThickness, maximumThickness, preferredThicknessFraction, automaticMaximumThickness;
@property NSInteger collapseBehavior;
@property NSLayoutPriority holdingPriority;
@end
@interface NSSplitViewController : NSViewController <NSSplitViewDelegate>
@property (strong) NSSplitView *splitView;
@property (copy) NSArray<NSSplitViewItem *> *splitViewItems;
@property CGFloat minimumThicknessForInlineSidebars;
- (void)addSplitViewItem:(NSSplitViewItem *)i;
- (void)insertSplitViewItem:(NSSplitViewItem *)i atIndex:(NSInteger)n;
- (void)removeSplitViewItem:(NSSplitViewItem *)i;
- (nullable NSSplitViewItem *)splitViewItemForViewController:(NSViewController *)c;
- (IBAction)toggleSidebar:(nullable id)sender;
@end
NS_ASSUME_NONNULL_END
