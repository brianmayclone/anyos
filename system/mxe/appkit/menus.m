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
