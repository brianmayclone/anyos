/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. */
#pragma once
#import <AppKit/NSEvents.h>
NS_ASSUME_NONNULL_BEGIN
@interface NSWindowTabGroup : NSObject
@property (readonly, copy) NSString *identifier; @property (readonly, copy) NSArray<NSWindow *> *windows; @property (readonly, getter=isTabBarVisible) BOOL tabBarVisible;
@property (getter=isOverviewVisible) BOOL overviewVisible; @property (nullable, assign) NSWindow *selectedWindow;
- (void)addWindow:(NSWindow *)w; - (void)insertWindow:(NSWindow *)w atIndex:(NSInteger)i; - (void)removeWindow:(NSWindow *)w;
@end
@interface NSWindow (NSWindowTabGroups)
@property (readonly, nullable) NSWindowTabGroup *tabGroup;
- (void)addTabbedWindow:(NSWindow *)window ordered:(NSWindowOrderingMode)ordered; - (void)mergeAllWindows:(nullable id)sender; - (void)moveTabToNewWindow:(nullable id)sender;
 @property (readonly, copy, nullable) NSArray<NSWindow *> *tabbedWindows;
@end
NS_ASSUME_NONNULL_END
