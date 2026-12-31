/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <AppKit/NSDrawing.h>
#import <AppKit/NSImages.h>
#import <AppKit/NSViews.h>
#import <AppKit/NSTexts.h>
NS_ASSUME_NONNULL_BEGIN

@interface NSColorSpace : NSObject <NSSecureCoding> { CGColorSpaceRef _space; }
@property (class, readonly) NSColorSpace *sRGBColorSpace, *deviceRGBColorSpace, *genericRGBColorSpace, *displayP3ColorSpace, *extendedSRGBColorSpace, *adobeRGB1998ColorSpace,
    *deviceGrayColorSpace, *genericGrayColorSpace, *genericGamma22GrayColorSpace, *deviceCMYKColorSpace, *genericCMYKColorSpace;
- (nullable instancetype)initWithCGColorSpace:(CGColorSpaceRef)s;
@property (nullable, readonly) CGColorSpaceRef CGColorSpace;
@property (readonly) NSInteger numberOfColorComponents, colorSpaceModel;
@property (nullable, readonly, copy) NSString *localizedName;
@property (nullable, readonly, copy) NSData *ICCProfileData;
@end
@interface NSColor (NSColorSpaces)
+ (NSColor *)colorWithColorSpace:(NSColorSpace *)s components:(const CGFloat *)c count:(NSInteger)n;
- (nullable NSColor *)colorUsingColorSpace:(NSColorSpace *)s;
@property (readonly) NSColorSpace *colorSpace;
@end

@interface NSCursor : NSObject <NSSecureCoding> { NSImage *_image; NSPoint _spot; }
@property (class, readonly) NSCursor *arrowCursor, *IBeamCursor, *pointingHandCursor, *closedHandCursor, *openHandCursor, *resizeLeftCursor, *resizeRightCursor,
    *resizeLeftRightCursor, *resizeUpCursor, *resizeDownCursor, *resizeUpDownCursor, *crosshairCursor, *disappearingItemCursor, *operationNotAllowedCursor,
    *dragLinkCursor, *dragCopyCursor, *contextualMenuCursor, *IBeamCursorForVerticalLayout, *currentCursor;
@property (class, nullable, readonly) NSCursor *currentSystemCursor;
- (instancetype)initWithImage:(nullable NSImage *)i hotSpot:(NSPoint)p;
@property (nullable, readonly) NSImage *image;
@property (readonly) NSPoint hotSpot;
- (void)set;
- (void)push;
- (void)pop;
+ (void)pop;
+ (void)hide;
+ (void)unhide;
+ (void)setHiddenUntilMouseMoves:(BOOL)y;
@end
@interface NSWindow (NSCursorRects)
- (void)discardCursorRects;
- (void)resetCursorRects;
@end
@interface NSView (NSCursorRects)
- (void)addCursorRect:(NSRect)r cursor:(NSCursor *)c;
- (void)removeCursorRect:(NSRect)r cursor:(NSCursor *)c;
- (void)discardCursorRects;
- (void)resetCursorRects;
@end

@interface NSTextInputContext : NSObject { id _client; }
@property (class, nullable, readonly) NSTextInputContext *currentInputContext;
- (instancetype)initWithClient:(id)c;
@property (readonly, assign) id client;
@property BOOL acceptsGlyphInfo;
@property (nullable, copy) NSArray *allowedInputSourceLocales, *keyboardInputSources;
@property (nullable, copy) NSString *selectedKeyboardInputSource;
- (void)activate;
- (void)deactivate;
- (BOOL)handleEvent:(NSEvent *)e;
- (void)discardMarkedText;
- (void)invalidateCharacterCoordinates;
@end
@interface NSView (NSInputContext)
@property (nullable, readonly) NSTextInputContext *inputContext;
@end

@interface NSTypesetter : NSObject { NSAttributedString *_text; }
@property (class, readonly) id sharedSystemTypesetter;
@property (copy, nullable) NSAttributedString *attributedString;
- (NSUInteger)actionForControlCharacterAtIndex:(NSUInteger)i;
- (CGFloat)baselineOffsetInLayoutManager:(NSLayoutManager *)manager glyphIndex:(NSUInteger)i;
@end
@interface NSATSTypesetter : NSTypesetter
@property (class, readonly) NSATSTypesetter *sharedTypesetter;
@end
@interface NSLayoutManager (NSTypesetters)
@property (nonatomic, strong, nullable) NSTypesetter *typesetter;
@end

typedef NSString *NSTouchBarItemIdentifier;
APPKIT_EXTERN NSTouchBarItemIdentifier const NSTouchBarItemIdentifierCharacterPicker, NSTouchBarItemIdentifierFixedSpaceLarge, NSTouchBarItemIdentifierFixedSpaceSmall,
    NSTouchBarItemIdentifierFlexibleSpace, NSTouchBarItemIdentifierOtherItemsProxy;
@interface NSTouchBarItem : NSObject { NSTouchBarItemIdentifier _identifier; }
- (instancetype)initWithIdentifier:(NSTouchBarItemIdentifier)i;
@property (readonly, copy) NSTouchBarItemIdentifier identifier;
@property float visibilityPriority;
@property (nullable, copy) NSString *customizationLabel;
@property (nullable, readonly) NSView *view;
@end
@interface NSCustomTouchBarItem : NSTouchBarItem
@property (nullable, retain) NSView *view;
@end
@class NSTouchBar;
@interface NSPopoverTouchBarItem : NSTouchBarItem
@property (nullable, retain) NSTouchBar *popoverTouchBar;
@property (nullable, retain) NSView *collapsedRepresentation;
@property (nullable, retain) NSImage *collapsedRepresentationImage;
@property (nullable, copy) NSString *collapsedRepresentationLabel;
@property BOOL showsCloseButton;
@end
@interface NSGroupTouchBarItem : NSTouchBarItem
+ (NSGroupTouchBarItem *)groupItemWithIdentifier:(NSString *)i items:(NSArray<NSTouchBarItem *> *)all;
@property (retain) NSTouchBar *groupTouchBar;
@end
@interface NSSliderTouchBarItem : NSTouchBarItem
@property (retain) NSSlider *slider;
@property (nullable, copy) NSString *label;
@property (nullable, assign) id target;
@property (nullable) SEL action;
@property double doubleValue;
@end
@interface NSTouchBar : NSObject
@property (nullable, copy) NSArray *defaultItemIdentifiers, *customizationAllowedItemIdentifiers;
@property (nullable, copy) NSString *customizationIdentifier;
@property (nullable, copy) NSSet *templateItems;
@property (nullable, copy) NSTouchBarItemIdentifier principalItemIdentifier;
@property (nullable, assign) id delegate;
@end
@interface NSResponder (NSTouchBarProvider)
@property (nullable, retain) NSTouchBar *touchBar;
- (nullable NSTouchBar *)makeTouchBar;
@end

@interface NSEvent (NSMonitors)
+ (nullable id)addLocalMonitorForEventsMatchingMask:(NSEventMask)m handler:(NSEvent *_Nullable (^)(NSEvent *))b;
+ (nullable id)addGlobalMonitorForEventsMatchingMask:(NSEventMask)m handler:(void (^)(NSEvent *))b;
+ (void)removeMonitor:(id)m;
@end
@interface NSWindow (NSMoreOfWindows)
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(nullable NSScreen *)screen;
@property (nullable, strong) NSColorSpace *colorSpace;
@property (copy) NSString *representedFilename;
@property (nullable, copy) NSURL *representedURL;
@property NSSize contentResizeIncrements, resizeIncrements;
@property NSInteger animationBehavior;
@property BOOL showsResizeIndicator;
@end
@interface NSView (NSMoreOfViews)
@property BOOL clipsToBounds;
@property CGFloat alphaValue;
@property (readonly) BOOL inLiveResize;
@property (readonly) NSInteger userInterfaceLayoutDirection;
@property (readonly) NSEdgeInsets safeAreaInsets;
- (NSRect)backingAlignedRect:(NSRect)r options:(NSUInteger)o;
- (NSInteger)addToolTipRect:(NSRect)r owner:(id)o userData:(nullable void *)d;
- (void)removeToolTip:(NSInteger)t;
- (void)removeAllToolTips;
@end
@interface NSColor (NSColorComponents)
@property (readonly) NSInteger numberOfComponents;
- (void)getComponents:(CGFloat *)c;
@end
@interface NSApplication (NSTouchBarCustomization)
@property (getter=isAutomaticCustomizeTouchBarMenuItemEnabled) BOOL automaticCustomizeTouchBarMenuItemEnabled;
- (IBAction)toggleTouchBarCustomizationPalette:(nullable id)sender;
@end
NS_ASSUME_NONNULL_END
