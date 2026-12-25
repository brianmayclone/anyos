/* Part of the macOS interface that MXE provides. Written from the public
   documentation, no file of Apple was used. */
#pragma once
#import <AppKit/NSViews.h>
NS_ASSUME_NONNULL_BEGIN
@class NSBundle;
typedef NSString *NSNibName;
@interface NSViewController : NSResponder
- (instancetype)initWithNibName:(nullable NSNibName)n bundle:(nullable NSBundle *)b;
@property (strong) NSView *view;
@property (readonly, copy, nullable) NSNibName nibName;
@property (readonly, strong, nullable) NSBundle *nibBundle;
@property (copy, nullable) NSString *title;
@property (strong, nullable) id representedObject;
@property (readonly, getter=isViewLoaded) BOOL viewLoaded;
@property NSSize preferredContentSize;
@property (readonly, assign, nullable) NSViewController *parentViewController;
@property (copy) NSArray<__kindof NSViewController *> *childViewControllers;
@property (readonly, assign, nullable) NSViewController *presentingViewController;
@property (readonly, strong, nullable) NSArray<__kindof NSViewController *> *presentedViewControllers;
- (void)addChildViewController:(NSViewController *)c; - (void)insertChildViewController:(NSViewController *)c atIndex:(NSInteger)i;
- (void)removeFromParentViewController; - (void)removeChildViewControllerAtIndex:(NSInteger)i;
- (void)transitionFromViewController:(NSViewController *)a toViewController:(NSViewController *)b options:(NSUInteger)o completionHandler:(void (^_Nullable)(void))done;
- (void)presentViewControllerAsSheet:(NSViewController *)c; - (void)presentViewControllerAsModalWindow:(NSViewController *)c;
- (void)presentViewController:(NSViewController *)c asPopoverRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)e behavior:(NSInteger)b;
- (void)dismissViewController:(NSViewController *)c; - (IBAction)dismissController:(nullable id)s;
- (void)loadView; - (void)loadViewIfNeeded; - (void)viewWillLayout; - (void)viewDidLayout; - (void)updateViewConstraints; - (void)viewDidLoad; - (void)viewWillAppear; - (void)viewDidAppear; - (void)viewWillDisappear; - (void)viewDidDisappear;
@end
NS_ASSUME_NONNULL_END
