// Parts of menus that hardly any program needs.
#import "kit.h"
#import <AppKit/NSMenus.h>

@implementation NSMenu (NSMenuPropertiesToUpdate)
// A menu is always brought up to date as a whole.
- (NSMenuProperties)propertiesToUpdate {
  return NSMenuPropertyItemTitle | NSMenuPropertyItemAttributedTitle | NSMenuPropertyItemKeyEquivalent | NSMenuPropertyItemImage
      | NSMenuPropertyItemEnabled | NSMenuPropertyItemAccessibilityDescription;
}
@end

// anyOS has no settings for the keys of single menu items.
@implementation NSMenuItem (NSUserKeys)
static BOOL uses_user_keys = YES;
+ (BOOL)usesUserKeyEquivalents { return uses_user_keys; }
// Shortcuts stay as programs give them. The wish is kept, for programs that ask again.
- (BOOL)allowsAutomaticKeyEquivalentLocalization { return !objc_getAssociatedObject(self, @selector(allowsAutomaticKeyEquivalentLocalization)); }
- (void)setAllowsAutomaticKeyEquivalentLocalization:(BOOL)y { objc_setAssociatedObject(self, @selector(allowsAutomaticKeyEquivalentLocalization), y ? nil : @NO, OBJC_ASSOCIATION_RETAIN); }
- (BOOL)allowsAutomaticKeyEquivalentMirroring { return !objc_getAssociatedObject(self, @selector(allowsAutomaticKeyEquivalentMirroring)); }
- (void)setAllowsAutomaticKeyEquivalentMirroring:(BOOL)y { objc_setAssociatedObject(self, @selector(allowsAutomaticKeyEquivalentMirroring), y ? nil : @NO, OBJC_ASSOCIATION_RETAIN); }
+ (void)setUsesUserKeyEquivalents:(BOOL)on { uses_user_keys = on; }
- (NSString *)userKeyEquivalent { return @""; }
- (NSEventModifierFlags)userKeyEquivalentModifierMask { return 0; }
@end

@implementation NSWindow (NSCurrentEvent)
- (NSEvent *)currentEvent { return [NSApp currentEvent]; }
@end

// Programs of others add nothing to a menu, and it reads from left to right.
@implementation NSMenu (NSContextMenus)
- (BOOL)allowsContextMenuPlugIns { return NO; }
- (void)setAllowsContextMenuPlugIns:(BOOL)y {}
- (NSInteger)userInterfaceLayoutDirection { return 0; }
- (void)setUserInterfaceLayoutDirection:(NSInteger)d {}
- (void)cancelTracking {}
- (void)cancelTrackingWithoutAnimation {}
@end
