// A controller whose children are the pages of a view with tabs. The styles in
// the toolbar and above the pages both show the tabs of libanyui above them.
#import "kit.h"
#import <objc/runtime.h>

@implementation NSTabViewItem (NSTabViewControllers)
+ (id)tabViewItemWithViewController:(NSViewController *)c { NSTabViewItem *i = [[[self alloc] initWithIdentifier:nil] autorelease]; [i setViewController:c]; return i; }
- (NSViewController *)viewController { return objc_getAssociatedObject(self, @selector(viewController)); }
- (void)setViewController:(NSViewController *)c {
  if (c == [self viewController]) return; objc_setAssociatedObject(self, @selector(viewController), c, OBJC_ASSOCIATION_RETAIN);
  if (![[self label] length] && [c title]) [self setLabel:[c title]]; if (![self identifier]) [self setIdentifier:c ? [NSString stringWithFormat:@"%p", c] : nil];
}
@end

@implementation NSTabViewController { NSTabView *_tabs; NSTabViewControllerTabStyle _style; }
@synthesize transitionOptions = _options, canPropagateSelectedChildViewControllerTitle = _passesTitle;
- (id)initWithNibName:(NSString *)n bundle:(NSBundle *)b { if ((self = [super initWithNibName:n bundle:b])) _passesTitle = YES; return self; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil;
  _passesTitle = YES; _style = [c decodeIntegerForKey:@"NSTabStyle"]; for (NSTabViewItem *i in [c decodeObjectForKey:@"NSTabViewItems"]) [self addTabViewItem:i]; return self;
}
- (void)dealloc { if ([_tabs delegate] == self) [_tabs setDelegate:nil]; [_tabs release]; [super dealloc]; }
- (NSTabView *)tabView {
  if (!_tabs) { _tabs = [[NSTabView alloc] initWithFrame:NSMakeRect(0, 0, 450, 300)]; [_tabs setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [_tabs setDelegate:self]; [self setTabStyle:_style]; }
  return _tabs;
}
- (void)setTabView:(NSTabView *)t { if (t == _tabs) return; [_tabs release]; _tabs = [t retain]; [t setDelegate:self]; }
- (void)loadView { [self setView:[self tabView]]; }
- (NSTabViewControllerTabStyle)tabStyle { return _style; }
- (void)setTabStyle:(NSTabViewControllerTabStyle)s { _style = s; [_tabs setTabViewType:s == NSTabViewControllerTabStyleUnspecified ? NSNoTabsNoBorder : s == NSTabViewControllerTabStyleSegmentedControlOnBottom ? NSBottomTabsBezelBorder : NSTopTabsBezelBorder]; }
- (NSArray *)tabViewItems { return [[self tabView] tabViewItems]; }
- (void)setTabViewItems:(NSArray *)a { for (NSTabViewItem *i in [self tabViewItems]) [self removeTabViewItem:i]; for (NSTabViewItem *i in a) [self addTabViewItem:i]; }
- (void)addTabViewItem:(NSTabViewItem *)i { [self insertTabViewItem:i atIndex:(NSInteger)[[self tabViewItems] count]]; }
- (void)insertTabViewItem:(NSTabViewItem *)i atIndex:(NSInteger)n {
  NSViewController *c = [i viewController]; if (c && [c parentViewController] != self) [super insertChildViewController:c atIndex:MIN(n, (NSInteger)[[self childViewControllers] count])];
  [[self tabView] insertTabViewItem:i atIndex:n];
}
- (void)removeTabViewItem:(NSTabViewItem *)i { [[i retain] autorelease]; [[self tabView] removeTabViewItem:i]; NSViewController *c = [i viewController]; if ([c parentViewController] == self) [c removeFromParentViewController]; }
// Children without an item get one.
- (void)insertChildViewController:(NSViewController *)c atIndex:(NSInteger)n { [super insertChildViewController:c atIndex:n]; if (![self tabViewItemForViewController:c]) [[self tabView] insertTabViewItem:[NSTabViewItem tabViewItemWithViewController:c] atIndex:MIN(n, (NSInteger)[[self tabViewItems] count])]; }
- (void)removeChildViewControllerAtIndex:(NSInteger)n { NSViewController *c = [[self childViewControllers] objectAtIndex:(NSUInteger)n]; NSTabViewItem *i = [self tabViewItemForViewController:c]; [super removeChildViewControllerAtIndex:n]; if (i) [[self tabView] removeTabViewItem:i]; }
- (NSTabViewItem *)tabViewItemForViewController:(NSViewController *)c { for (NSTabViewItem *i in [self tabViewItems]) if ([i viewController] == c) return i; return nil; }
- (NSInteger)selectedTabViewItemIndex { NSTabViewItem *i = [[self tabView] selectedTabViewItem]; return i ? [[self tabView] indexOfTabViewItem:i] : -1; }
- (void)setSelectedTabViewItemIndex:(NSInteger)n { [[self tabView] selectTabViewItemAtIndex:n]; }
- (void)tabView:(NSTabView *)t didSelectTabViewItem:(NSTabViewItem *)i { if (_passesTitle && [[i viewController] title]) [self setTitle:[[i viewController] title]]; }
@end
