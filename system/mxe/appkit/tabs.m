// Windows as tabs of one another. anyOS shows each window on its own, so every
// window is alone in its group and never has a bar with tabs.
#import "kit.h"
#import <objc/runtime.h>

@implementation NSWindowTabGroup { __weak NSWindow *_window; }
- (id)_initWithWindow:(NSWindow *)w { if ((self = [super init])) _window = w; return self; }
- (NSWindow *)_window { return _window; }
- (NSString *)identifier { NSString *i = [[self _window] tabbingIdentifier]; return i ? i : @""; }
- (NSArray *)windows { NSWindow *w = [self _window]; return w ? [NSArray arrayWithObject:w] : [NSArray array]; }
- (NSWindow *)selectedWindow { return [self _window]; } - (void)setSelectedWindow:(NSWindow *)w { if (w && w == [self _window]) [w makeKeyAndOrderFront:nil]; }
- (BOOL)isTabBarVisible { return NO; } - (BOOL)isOverviewVisible { return NO; } - (void)setOverviewVisible:(BOOL)y {}
- (void)addWindow:(NSWindow *)w { [w orderFront:nil]; } - (void)insertWindow:(NSWindow *)w atIndex:(NSInteger)i { [w orderFront:nil]; } - (void)removeWindow:(NSWindow *)w {}
@end

@implementation NSWindow (NSTabGroups)
// Windows with tabs do not exist here, so every window stays one of its own.
- (void)addTabbedWindow:(NSWindow *)w ordered:(NSWindowOrderingMode)o { [w orderWindow:o relativeTo:[self windowNumber]]; }
- (void)mergeAllWindows:(id)s { } - (void)moveTabToNewWindow:(id)s { }
- (NSWindowTabGroup *)tabGroup {
  NSWindowTabGroup *g = objc_getAssociatedObject(self, @selector(tabGroup)); if (g) return g;
  g = [[[NSWindowTabGroup alloc] _initWithWindow:self] autorelease]; objc_setAssociatedObject(self, @selector(tabGroup), g, OBJC_ASSOCIATION_RETAIN); return g;
}
- (NSArray *)tabbedWindows { return nil; }
@end
@implementation NSResponder (NSTabRestoring)
// Programs start without the windows of last time.
+ (NSArray *)restorableStateKeyPaths { return [NSArray array]; } - (void)invalidateRestorableState {}
- (void)encodeRestorableStateWithCoder:(NSCoder *)c {} - (void)restoreStateWithCoder:(NSCoder *)c {}
@end
