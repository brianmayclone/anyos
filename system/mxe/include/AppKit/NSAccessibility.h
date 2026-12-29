/* Part of the macOS interface that MXE provides. Written from the public
   documentation. What views tell about themselves to screen readers. */
#pragma once
#import <AppKit/NSViews.h>
NS_ASSUME_NONNULL_BEGIN
typedef NSString *NSAccessibilityRole, *NSAccessibilitySubrole;

/* Everything here is kept, nobody reads it out yet. */
@protocol NSAccessibility <NSObject>
@property (getter=isAccessibilityElement) BOOL accessibilityElement;
@property (getter=isAccessibilityEnabled) BOOL accessibilityEnabled;
@property (getter=isAccessibilityHidden) BOOL accessibilityHidden;
@property NSRect accessibilityFrame;
@property (copy, nullable) NSString *accessibilityLabel, *accessibilityTitle, *accessibilityHelp, *accessibilityIdentifier,
    *accessibilityRoleDescription, *accessibilityValueDescription, *accessibilityPlaceholderValue;
@property (copy, nullable) NSAccessibilityRole accessibilityRole;
@property (copy, nullable) NSAccessibilitySubrole accessibilitySubrole;
@property (strong, nullable) id accessibilityValue, accessibilityTitleUIElement;
@property (weak, nullable) id accessibilityParent;
@property (copy, nullable) NSArray *accessibilityChildren, *accessibilitySharedFocusElements, *accessibilityLinkedUIElements,
    *accessibilityCustomRotors, *accessibilityCustomActions;
@end

@interface NSResponder (NSAccessibility) <NSAccessibility>
@end
@interface NSView (MXEAccessibilityFocus)
@property (getter=isAccessibilityFocused) BOOL accessibilityFocused;
@end
@interface NSCell (NSAccessibility) <NSAccessibility>
@end
@interface NSWorkspace (NSAccessibility)
@property (readonly, getter=isVoiceOverEnabled) BOOL voiceOverEnabled;
@property (readonly, getter=isSwitchControlEnabled) BOOL switchControlEnabled;
@end
APPKIT_EXTERN NSRect NSAccessibilityFrameInView(NSView *v, NSRect r);
APPKIT_EXTERN NSPoint NSAccessibilityPointInView(NSView *v, NSPoint p);
APPKIT_EXTERN NSString *_Nullable NSAccessibilityRoleDescription(NSAccessibilityRole r, NSAccessibilitySubrole _Nullable s);
APPKIT_EXTERN NSString *_Nullable NSAccessibilityRoleDescriptionForUIElement(id o);
NS_ASSUME_NONNULL_END
