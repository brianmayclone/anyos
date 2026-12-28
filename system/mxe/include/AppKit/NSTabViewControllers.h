/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. */
#pragma once
#import <AppKit/NSNibs.h>
#import <AppKit/NSViewControllers.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSTabViewControllerTabStyle) { NSTabViewControllerTabStyleSegmentedControlOnTop, NSTabViewControllerTabStyleSegmentedControlOnBottom, NSTabViewControllerTabStyleToolbar, NSTabViewControllerTabStyleUnspecified = -1 };
@interface NSTabViewItem (NSTabViewControllers)
+ (instancetype)tabViewItemWithViewController:(NSViewController *)c;
@property (strong, nullable) NSViewController *viewController;
@end
@interface NSTabViewController : NSViewController
@property NSTabViewControllerTabStyle tabStyle; @property (strong) NSTabView *tabView; @property NSUInteger transitionOptions; @property BOOL canPropagateSelectedChildViewControllerTitle;
@property (copy) NSArray<NSTabViewItem *> *tabViewItems; @property NSInteger selectedTabViewItemIndex;
- (void)addTabViewItem:(NSTabViewItem *)i; - (void)insertTabViewItem:(NSTabViewItem *)i atIndex:(NSInteger)n; - (void)removeTabViewItem:(NSTabViewItem *)i; - (nullable NSTabViewItem *)tabViewItemForViewController:(NSViewController *)c;
@end
NS_ASSUME_NONNULL_END
