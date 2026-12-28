/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSViews.h>
NS_ASSUME_NONNULL_BEGIN
@interface NSControl : NSView
@property (assign, nullable) id target;
@property (nullable) SEL action;
@property NSInteger tag;
@property (getter=isEnabled) BOOL enabled;
@property (getter=isContinuous) BOOL continuous;
@property BOOL refusesFirstResponder;
@property (copy, nullable) NSString *stringValue;
@property (copy, nullable) NSAttributedString *attributedStringValue;
@property (strong, nullable) id objectValue;
@property int intValue;
@property NSInteger integerValue;
@property float floatValue;
@property double doubleValue;
@property (strong, nullable) NSFont *font;
@property NSTextAlignment alignment;
- (BOOL)sendAction:(nullable SEL)a to:(nullable id)t; - (void)performClick:(nullable id)s; - (void)sizeToFit;
- (void)takeStringValueFrom:(nullable id)s; - (void)takeIntValueFrom:(nullable id)s; - (void)takeDoubleValueFrom:(nullable id)s;
@end
APPKIT_EXTERN NSNotificationName const NSControlTextDidBeginEditingNotification, NSControlTextDidChangeNotification, NSControlTextDidEndEditingNotification;

typedef NS_ENUM(NSUInteger, NSButtonType) { NSButtonTypeMomentaryLight, NSButtonTypePushOnPushOff, NSButtonTypeToggle, NSButtonTypeSwitch, NSButtonTypeRadio, NSButtonTypeMomentaryChange, NSButtonTypeOnOff, NSButtonTypeMomentaryPushIn };
@class NSImage;
typedef NS_ENUM(NSUInteger, NSCellImagePosition) { NSNoImage, NSImageOnly, NSImageLeft, NSImageRight, NSImageBelow, NSImageAbove, NSImageOverlaps, NSImageLeading, NSImageTrailing };
@interface NSButton : NSControl
+ (instancetype)buttonWithImage:(NSImage *)i target:(nullable id)o action:(nullable SEL)a;
+ (instancetype)buttonWithTitle:(NSString *)t image:(NSImage *)i target:(nullable id)o action:(nullable SEL)a;
@property (strong, nullable) NSImage *image, *alternateImage;
@property NSCellImagePosition imagePosition;
@property (copy, nullable) NSColor *contentTintColor;
+ (instancetype)buttonWithTitle:(NSString *)t target:(nullable id)o action:(nullable SEL)a;
+ (instancetype)checkboxWithTitle:(NSString *)t target:(nullable id)o action:(nullable SEL)a;
+ (instancetype)radioButtonWithTitle:(NSString *)t target:(nullable id)o action:(nullable SEL)a;
@property (copy) NSString *title, *alternateTitle, *keyEquivalent;
@property NSEventModifierFlags keyEquivalentModifierMask;
@property NSControlStateValue state;
@property BOOL allowsMixedState;
@property (getter=isBordered) BOOL bordered;
@property NSUInteger bezelStyle;
- (void)setButtonType:(NSButtonType)t; - (void)setNextState;
@end
@interface NSSwitch : NSControl
@property NSControlStateValue state;
@end
@interface NSTextField : NSControl
+ (instancetype)labelWithString:(NSString *)s; + (instancetype)wrappingLabelWithString:(NSString *)s; + (instancetype)textFieldWithString:(NSString *)s;
@property (copy, nullable) NSString *placeholderString;
@property (copy, nullable) NSColor *textColor, *backgroundColor;
@property (getter=isEditable) BOOL editable;
@property (getter=isSelectable) BOOL selectable;
@property (getter=isBordered) BOOL bordered;
@property (getter=isBezeled) BOOL bezeled;
@property BOOL drawsBackground;
@property (assign, nullable) id delegate;
- (void)selectText:(nullable id)s;
@property NSLineBreakMode lineBreakMode;
@property BOOL usesSingleLineMode;
@property NSInteger maximumNumberOfLines;
@property CGFloat preferredMaxLayoutWidth;
@end
@interface NSSecureTextField : NSTextField
@end
@interface NSSearchField : NSTextField
@property (strong, nullable) NSMenu *searchMenuTemplate;
@property (copy, nullable) NSString *recentsAutosaveName;
@property BOOL sendsWholeSearchString, sendsSearchStringImmediately;
@end
@interface NSSlider : NSControl
+ (instancetype)sliderWithValue:(double)v minValue:(double)a maxValue:(double)b target:(nullable id)t action:(nullable SEL)s;
@property double minValue, maxValue;
@end
@interface NSProgressIndicator : NSView
@property double minValue, maxValue, doubleValue;
@property (getter=isIndeterminate) BOOL indeterminate;
@property (getter=isDisplayedWhenStopped) BOOL displayedWhenStopped;
@property (getter=isBezeled) BOOL bezeled;
@property NSUInteger style;
- (void)startAnimation:(nullable id)s; - (void)stopAnimation:(nullable id)s; - (void)incrementBy:(double)d;
@end
@interface NSPopUpButton : NSButton
- (instancetype)initWithFrame:(NSRect)r pullsDown:(BOOL)p;
@property BOOL pullsDown;
@property (strong, nullable) NSMenu *menu;
@property (readonly) NSInteger numberOfItems, indexOfSelectedItem, selectedTag;
@property (readonly, copy) NSArray<NSString *> *itemTitles;
@property (readonly, copy) NSArray<NSMenuItem *> *itemArray;
@property (readonly, nullable) NSMenuItem *selectedItem;
@property (readonly, copy, nullable) NSString *titleOfSelectedItem;
- (NSInteger)indexOfItemWithRepresentedObject:(nullable id)o;
- (void)addItemWithTitle:(NSString *)t; - (void)addItemsWithTitles:(NSArray<NSString *> *)t; - (void)removeAllItems; - (void)removeItemAtIndex:(NSInteger)i; - (nullable NSMenuItem *)itemAtIndex:(NSInteger)i; - (nullable NSMenuItem *)lastItem;
- (void)selectItemAtIndex:(NSInteger)i; - (void)selectItemWithTitle:(NSString *)t; - (BOOL)selectItemWithTag:(NSInteger)t; - (void)selectItem:(nullable NSMenuItem *)i;
@end
@interface NSBox : NSView
- (void)sizeToFit; - (id)titleCell;
@property (strong) NSFont *titleFont; @property (readonly) NSRect titleRect, borderRect;
@property (copy) NSString *title;
@property (strong, nullable) NSView *contentView;
@property NSUInteger boxType, titlePosition, borderType;
@property CGFloat cornerRadius, borderWidth;
@property (copy) NSColor *fillColor, *borderColor;
@property (getter=isTransparent) BOOL transparent;
@property NSSize contentViewMargins;
@end
typedef NS_ENUM(NSUInteger, NSAlertStyle) { NSAlertStyleWarning, NSAlertStyleInformational, NSAlertStyleCritical };
enum { NSAlertFirstButtonReturn = 1000, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn };
@interface NSAlert : NSObject
@property (copy) NSString *messageText, *informativeText;
@property NSAlertStyle alertStyle;
@property (strong, nullable) NSView *accessoryView;
@property (readonly, copy) NSArray<NSButton *> *buttons;
@property (readonly, strong) NSWindow *window;
@property BOOL showsSuppressionButton;
@property (readonly, strong, nullable) NSButton *suppressionButton;
- (NSButton *)addButtonWithTitle:(NSString *)t; - (NSModalResponse)runModal;
- (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^_Nullable)(NSModalResponse r))h;
- (void)layout;
@end
NS_ASSUME_NONNULL_END
