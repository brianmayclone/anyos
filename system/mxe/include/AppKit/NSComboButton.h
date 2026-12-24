/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSControls.h>
#import <AppKit/NSEvents.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSComboButtonStyle) { NSComboButtonStyleSplit, NSComboButtonStyleUnified };
/* A button with a menu for further actions. */
@interface NSComboButton : NSControl
+ (instancetype)comboButtonWithTitle:(NSString *)t menu:(nullable NSMenu *)m target:(nullable id)o action:(nullable SEL)a;
+ (instancetype)comboButtonWithImage:(NSImage *)i menu:(nullable NSMenu *)m target:(nullable id)o action:(nullable SEL)a;
+ (instancetype)comboButtonWithTitle:(NSString *)t image:(nullable NSImage *)i menu:(nullable NSMenu *)m target:(nullable id)o action:(nullable SEL)a;
@property (copy) NSString *title;
@property (nullable, strong) NSImage *image;
@property NSImageScaling imageScaling;
@property (strong) NSMenu *menu;
@property NSComboButtonStyle style;
@end
NS_ASSUME_NONNULL_END
