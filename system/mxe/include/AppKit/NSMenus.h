/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSEvents.h>
#import <AppKit/NSControls.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_OPTIONS(NSUInteger, NSMenuProperties) {
  NSMenuPropertyItemTitle = 1, NSMenuPropertyItemAttributedTitle = 2, NSMenuPropertyItemKeyEquivalent = 4,
  NSMenuPropertyItemImage = 8, NSMenuPropertyItemEnabled = 16, NSMenuPropertyItemAccessibilityDescription = 32
};
@interface NSMenu (NSMenuPropertiesToUpdate)
@property (readonly) NSMenuProperties propertiesToUpdate;
@end
/* Keys that the user has given to a menu item in the settings of the system. */
@interface NSMenuItem (NSUserKeys)
@property (class) BOOL usesUserKeyEquivalents; @property BOOL allowsAutomaticKeyEquivalentLocalization, allowsAutomaticKeyEquivalentMirroring;
@property (readonly, copy) NSString *userKeyEquivalent;
@property (readonly) NSEventModifierFlags userKeyEquivalentModifierMask;
@end
NS_ASSUME_NONNULL_END
