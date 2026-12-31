/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSControls.h>
#import <AppKit/NSImages.h>
#import <AppKit/NSNibs.h>
NS_ASSUME_NONNULL_BEGIN
@class NSToolbar, NSToolbarItem;
typedef NSString *NSToolbarItemIdentifier;
APPKIT_EXTERN NSToolbarItemIdentifier const NSToolbarSpaceItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarSeparatorItemIdentifier, NSToolbarShowColorsItemIdentifier, NSToolbarShowFontsItemIdentifier, NSToolbarPrintItemIdentifier, NSToolbarCustomizeToolbarItemIdentifier;
APPKIT_EXTERN NSNotificationName const NSToolbarWillAddItemNotification, NSToolbarDidRemoveItemNotification;
typedef NS_ENUM(NSUInteger, NSToolbarDisplayMode) { NSToolbarDisplayModeDefault, NSToolbarDisplayModeIconAndLabel, NSToolbarDisplayModeIconOnly, NSToolbarDisplayModeLabelOnly };
typedef NS_ENUM(NSUInteger, NSToolbarSizeMode) { NSToolbarSizeModeDefault, NSToolbarSizeModeRegular, NSToolbarSizeModeSmall };
@protocol NSToolbarDelegate <NSObject>
@optional
- (nullable NSToolbarItem *)toolbar:(NSToolbar *)t itemForItemIdentifier:(NSToolbarItemIdentifier)i willBeInsertedIntoToolbar:(BOOL)y;
- (NSArray<NSToolbarItemIdentifier> *)toolbarDefaultItemIdentifiers:(NSToolbar *)t; - (NSArray<NSToolbarItemIdentifier> *)toolbarAllowedItemIdentifiers:(NSToolbar *)t; - (NSArray<NSToolbarItemIdentifier> *)toolbarSelectableItemIdentifiers:(NSToolbar *)t;
- (void)toolbarWillAddItem:(NSNotification *)n; - (void)toolbarDidRemoveItem:(NSNotification *)n;
@end
@protocol NSToolbarItemValidation <NSObject>
- (BOOL)validateToolbarItem:(NSToolbarItem *)i;
@end
@protocol NSValidatedUserInterfaceItem
@property (readonly, nullable) SEL action;
@property (readonly) NSInteger tag;
@end
@protocol NSUserInterfaceValidations
- (BOOL)validateUserInterfaceItem:(id<NSValidatedUserInterfaceItem>)i;
@end
// A row of controls above the content of a window.
@interface NSToolbar : NSObject
- (instancetype)initWithIdentifier:(NSString *)i;
@property (readonly, copy) NSString *identifier;
@property (assign, nullable) id<NSToolbarDelegate> delegate;
@property (getter=isVisible) BOOL visible;
@property NSToolbarDisplayMode displayMode;
@property NSToolbarSizeMode sizeMode;
@property BOOL allowsUserCustomization, autosavesConfiguration, showsBaselineSeparator, allowsExtensionItems;
@property (readonly) BOOL customizationPaletteIsRunning;
@property (copy, nullable) NSToolbarItemIdentifier selectedItemIdentifier, centeredItemIdentifier;
@property (readonly, copy) NSArray<NSToolbarItem *> *items;
@property (readonly, copy, nullable) NSArray<NSToolbarItem *> *visibleItems;
- (void)insertItemWithItemIdentifier:(NSToolbarItemIdentifier)i atIndex:(NSInteger)n; - (void)removeItemAtIndex:(NSInteger)n; - (void)runCustomizationPalette:(nullable id)s; - (void)validateVisibleItems;
@end
typedef NSInteger NSToolbarItemVisibilityPriority;
@class NSSearchField;
@interface NSToolbarItem : NSObject <NSCopying>
- (instancetype)initWithItemIdentifier:(NSToolbarItemIdentifier)i;
@property (readonly, copy) NSToolbarItemIdentifier itemIdentifier;
@property (readonly, assign, nullable) NSToolbar *toolbar;
@property (copy) NSString *label, *paletteLabel, *title;
@property (copy, nullable) NSString *toolTip;
@property (strong, nullable) NSMenuItem *menuFormRepresentation;
@property NSInteger tag;
@property (assign, nullable) id target;
@property (nullable) SEL action;
@property (getter=isEnabled) BOOL enabled;
@property (strong, nullable) NSImage *image;
@property (strong, nullable) NSView *view;
@property (getter=isBordered) BOOL bordered;
@property (getter=isNavigational) BOOL navigational;
@property NSSize minSize, maxSize;
@property NSToolbarItemVisibilityPriority visibilityPriority;
@property BOOL autovalidates;
@property (readonly) BOOL allowsDuplicatesInToolbar;
- (void)validate;
@end
typedef NS_ENUM(NSInteger, NSToolbarItemGroupSelectionMode) { NSToolbarItemGroupSelectionModeSelectOne, NSToolbarItemGroupSelectionModeSelectAny, NSToolbarItemGroupSelectionModeMomentary };
@interface NSToolbarItemGroup : NSToolbarItem
@property (copy) NSArray<NSToolbarItem *> *subitems;
@property NSInteger selectedIndex;
@property NSToolbarItemGroupSelectionMode selectionMode;
@property NSInteger controlRepresentation;
+ (instancetype)groupWithItemIdentifier:(NSString *)name titles:(NSArray<NSString *> *)titles selectionMode:(NSToolbarItemGroupSelectionMode)mode labels:(nullable NSArray<NSString *> *)labels target:(nullable id)target action:(nullable SEL)action;
+ (instancetype)groupWithItemIdentifier:(NSString *)name images:(NSArray<NSImage *> *)images selectionMode:(NSToolbarItemGroupSelectionMode)mode labels:(nullable NSArray<NSString *> *)labels target:(nullable id)target action:(nullable SEL)action;
- (BOOL)isSelectedAtIndex:(NSInteger)i;
- (void)setSelected:(BOOL)on atIndex:(NSInteger)i;
@end

@interface NSTitlebarAccessoryViewController : NSViewController
@property NSLayoutAttribute layoutAttribute;
@property CGFloat fullScreenMinHeight;
@property (getter=isHidden) BOOL hidden;
@property BOOL automaticallyAdjustsSize;
@end
typedef NS_ENUM(NSInteger, NSWindowToolbarStyle) { NSWindowToolbarStyleAutomatic, NSWindowToolbarStyleExpanded, NSWindowToolbarStylePreference, NSWindowToolbarStyleUnified, NSWindowToolbarStyleUnifiedCompact };
typedef NS_ENUM(NSInteger, NSWindowTitleVisibility) { NSWindowTitleVisible, NSWindowTitleHidden };
typedef NS_ENUM(NSUInteger, NSWindowButton) { NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton, NSWindowToolbarButton, NSWindowDocumentIconButton };
@interface NSWindow (NSBars)
@property (strong, nullable) NSToolbar *toolbar;
@property NSWindowToolbarStyle toolbarStyle;
@property NSWindowTitleVisibility titleVisibility;
@property (copy) NSString *subtitle;
@property BOOL titlebarAppearsTransparent;
@property (copy) NSArray<NSTitlebarAccessoryViewController *> *titlebarAccessoryViewControllers;
- (void)addTitlebarAccessoryViewController:(NSTitlebarAccessoryViewController *)c; - (void)insertTitlebarAccessoryViewController:(NSTitlebarAccessoryViewController *)c atIndex:(NSInteger)i; - (void)removeTitlebarAccessoryViewControllerAtIndex:(NSInteger)i;
- (void)toggleToolbarShown:(nullable id)s; - (void)runToolbarCustomizationPalette:(nullable id)s;
- (nullable NSButton *)standardWindowButton:(NSWindowButton)b;
+ (nullable NSButton *)standardWindowButton:(NSWindowButton)b forStyleMask:(NSWindowStyleMask)m;
@end

// A window that belongs to another one and blocks it.
@interface NSWindow (NSSheets)
- (void)beginSheet:(NSWindow *)s completionHandler:(void (^_Nullable)(NSModalResponse r))b; - (void)beginCriticalSheet:(NSWindow *)s completionHandler:(void (^_Nullable)(NSModalResponse r))b;
- (void)endSheet:(NSWindow *)s; - (void)endSheet:(NSWindow *)s returnCode:(NSModalResponse)r;
@property (readonly, nullable) NSWindow *attachedSheet, *sheetParent;
@property (readonly, copy) NSArray<NSWindow *> *sheets;
@property (readonly, getter=isSheet) BOOL sheet;
@property (copy, nullable) NSArray<NSWindow *> *childWindows;
@property (assign, nullable) NSWindow *parentWindow;
- (void)addChildWindow:(NSWindow *)w ordered:(NSInteger)p; - (void)removeChildWindow:(NSWindow *)w;
@end

typedef NS_ENUM(NSInteger, NSPopoverBehavior) { NSPopoverBehaviorApplicationDefined, NSPopoverBehaviorTransient, NSPopoverBehaviorSemitransient };
@class NSPopover;
@protocol NSPopoverDelegate <NSObject>
@optional
- (BOOL)popoverShouldClose:(NSPopover *)p; - (void)popoverWillShow:(NSNotification *)n; - (void)popoverDidShow:(NSNotification *)n; - (void)popoverWillClose:(NSNotification *)n; - (void)popoverDidClose:(NSNotification *)n;
@end
APPKIT_EXTERN NSNotificationName const NSPopoverWillShowNotification, NSPopoverDidShowNotification, NSPopoverWillCloseNotification, NSPopoverDidCloseNotification;
@interface NSPopover : NSResponder
@property (assign, nullable) id<NSPopoverDelegate> delegate;
@property (strong, nullable) NSViewController *contentViewController;
@property NSPopoverBehavior behavior;
@property NSSize contentSize;
@property NSRect positioningRect;
@property BOOL animates;
@property (readonly, getter=isShown) BOOL shown;
- (void)showRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)e; - (void)performClose:(nullable id)s; - (void)close;
@end
// A button of the toolbar that opens a menu, and a field to search.
@interface NSMenuToolbarItem : NSToolbarItem
@property (strong) NSMenu *menu;
@property BOOL showsIndicator;
@end
@interface NSSearchToolbarItem : NSToolbarItem
@property (strong) NSSearchField *searchField;
@property BOOL resignsFirstResponderWithCancel;
@property CGFloat preferredWidthForSearchField;
- (void)beginSearchInteraction; - (void)endSearchInteraction;
@end
NS_ASSUME_NONNULL_END
