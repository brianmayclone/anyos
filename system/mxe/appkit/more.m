// Names and small classes that toolkits with their own widgets ask for.
#import "view.h"
#define NAME(k, v) NSString *const k = @v;
#define SAME(k) NSString *const k = @#k;
NAME(NSAccessibilityAnnouncementKey, "AXAnnouncementKey") NAME(NSAccessibilityAnnouncementRequestedNotification, "AXAnnouncementRequested") NAME(NSAccessibilityApplicationRole, "AXApplication") NAME(NSAccessibilityAttributedStringForRangeParameterizedAttribute, "AXAttributedStringForRange")
NAME(NSAccessibilityBoundsForRangeParameterizedAttribute, "AXBoundsForRange") NAME(NSAccessibilityButtonRole, "AXButton") NAME(NSAccessibilityCellRole, "AXCell") NAME(NSAccessibilityCheckBoxRole, "AXCheckBox")
NAME(NSAccessibilityChildrenAttribute, "AXChildren") NAME(NSAccessibilityColorWellRole, "AXColorWell") NAME(NSAccessibilityColumnRole, "AXColumn") NAME(NSAccessibilityComboBoxRole, "AXComboBox")
NAME(NSAccessibilityDecrementAction, "AXDecrement") NAME(NSAccessibilityFocusedAttribute, "AXFocused") NAME(NSAccessibilityFocusedUIElementChangedNotification, "AXFocusedUIElementChanged") NAME(NSAccessibilityGroupRole, "AXGroup")
NAME(NSAccessibilityGrowAreaRole, "AXGrowArea") NAME(NSAccessibilityImageRole, "AXImage") NAME(NSAccessibilityIncrementAction, "AXIncrement") NAME(NSAccessibilityIncrementorRole, "AXIncrementor")
NAME(NSAccessibilityLanguageAttribute, "AXLanguage") NAME(NSAccessibilityLineForIndexParameterizedAttribute, "AXLineForIndex") NAME(NSAccessibilityLinkRole, "AXLink") NAME(NSAccessibilityListRole, "AXList")
NAME(NSAccessibilityMenuBarRole, "AXMenuBar") NAME(NSAccessibilityMenuButtonRole, "AXMenuButton") NAME(NSAccessibilityMenuItemRole, "AXMenuItem") NAME(NSAccessibilityMenuRole, "AXMenu")
NAME(NSAccessibilityOutlineRole, "AXOutline") NAME(NSAccessibilityPopUpButtonRole, "AXPopUpButton") NAME(NSAccessibilityPressAction, "AXPress") NAME(NSAccessibilityPriorityKey, "AXPriorityKey")
NAME(NSAccessibilityProgressIndicatorRole, "AXProgressIndicator") NAME(NSAccessibilityRadioButtonRole, "AXRadioButton") NAME(NSAccessibilityRaiseAction, "AXRaise") NAME(NSAccessibilityRangeForLineParameterizedAttribute, "AXRangeForLine")
NAME(NSAccessibilityRangeForPositionParameterizedAttribute, "AXRangeForPosition") NAME(NSAccessibilityRowRole, "AXRow") NAME(NSAccessibilityScrollBarRole, "AXScrollBar") NAME(NSAccessibilitySearchFieldSubrole, "AXSearchField")
NAME(NSAccessibilitySecureTextFieldSubrole, "AXSecureTextField") NAME(NSAccessibilitySelectedTextChangedNotification, "AXSelectedTextChanged") NAME(NSAccessibilitySelectedTextRangeAttribute, "AXSelectedTextRange") NAME(NSAccessibilityShowMenuAction, "AXShowMenu")
NAME(NSAccessibilitySliderRole, "AXSlider") NAME(NSAccessibilitySplitGroupRole, "AXSplitGroup") NAME(NSAccessibilitySplitterRole, "AXSplitter") NAME(NSAccessibilityStaticTextRole, "AXStaticText")
NAME(NSAccessibilityStringForRangeParameterizedAttribute, "AXStringForRange") NAME(NSAccessibilityStyleRangeForIndexParameterizedAttribute, "AXStyleRangeForIndex") NAME(NSAccessibilitySwitchSubrole, "AXSwitch") NAME(NSAccessibilityTabButtonSubrole, "AXTabButton")
NAME(NSAccessibilityTabGroupRole, "AXTabGroup") NAME(NSAccessibilityTableRole, "AXTable") NAME(NSAccessibilityTextAreaRole, "AXTextArea") NAME(NSAccessibilityTextFieldRole, "AXTextField")
NAME(NSAccessibilityTitleChangedNotification, "AXTitleChanged") NAME(NSAccessibilityToolbarRole, "AXToolbar") NAME(NSAccessibilityUIElementDestroyedNotification, "AXUIElementDestroyed") NAME(NSAccessibilityUnknownRole, "AXUnknown")
NAME(NSAccessibilityValueAttribute, "AXValue") NAME(NSAccessibilityValueChangedNotification, "AXValueChanged") NAME(NSAccessibilityValueIndicatorRole, "AXValueIndicator") NAME(NSAccessibilityWindowRole, "AXWindow")
NAME(NSPasteboardNameGeneral, "Apple CFPasteboard general") NAME(NSPasteboardNameDrag, "Apple CFPasteboard drag") NAME(NSPasteboardTypeHTML, "public.html") NAME(NSPasteboardTypeRTF, "public.rtf") NAME(NSPasteboardTypeRTFD, "com.apple.flat-rtfd") NAME(NSPasteboardTypePDF, "com.adobe.pdf") NAME(NSPasteboardTypeTIFF, "public.tiff") NAME(NSPasteboardTypeColor, "com.apple.cocoa.pasteboard.color") NAME(NSPasteboardTypeFont, "com.apple.cocoa.pasteboard.character-formatting") NAME(NSPasteboardTypeRuler, "com.apple.cocoa.pasteboard.paragraph-formatting") NAME(NSPasteboardTypeTabularText, "public.utf8-tab-separated-values-text") NAME(NSPasteboardTypeMultipleTextSelection, "com.apple.cocoa.pasteboard.multiple-text-selection") NAME(NSFileContentsPboardType, "NXFileContentsPboardType") NAME(NSObliquenessAttributeName, "NSObliqueness")
SAME(NSApplicationWillBecomeActiveNotification) SAME(NSApplicationWillResignActiveNotification) SAME(NSFontSetChangedNotification) SAME(NSMenuDidBeginTrackingNotification) SAME(NSPreferredScrollerStyleDidChangeNotification) SAME(NSSystemColorsDidChangeNotification) SAME(NSTextInputContextKeyboardSelectionDidChangeNotification) SAME(NSWindowDidChangeBackingPropertiesNotification) SAME(NSWindowDidChangeScreenNotification) SAME(NSWindowDidEndLiveResizeNotification) SAME(NSWindowDidEnterFullScreenNotification) SAME(NSWindowDidExitFullScreenNotification) SAME(NSWindowWillStartLiveResizeNotification) SAME(NSWorkspaceApplicationKey) SAME(NSWorkspaceDidActivateApplicationNotification) SAME(NSWorkspaceDidDeactivateApplicationNotification) SAME(NSWorkspaceSessionDidResignActiveNotification)

// Nobody reads the screen to the user yet, so announcements go nowhere.
void NSAccessibilityPostNotification(id e, NSString *n) { } void NSAccessibilityPostNotificationWithUserInfo(id e, NSString *n, NSDictionary *d) { } NSString *NSAccessibilityRoleDescription(NSString *r, NSString *s) { return [(s ? s : r) hasPrefix:@"AX"] ? [[(s ? s : r) substringFromIndex:2] lowercaseString] : @""; }
id NSAccessibilityUnignoredAncestor(id e) { return e; } id NSAccessibilityUnignoredDescendant(id e) { return e; } NSArray *NSAccessibilityUnignoredChildren(NSArray *a) { return a; } NSArray *NSAccessibilityUnignoredChildrenForOnlyChild(id e) { return e ? [NSArray arrayWithObject:e] : [NSArray array]; }
int NSBestDepth(NSString *s, NSInteger bits, NSInteger all, BOOL flat, BOOL *exact) { if (exact) *exact = bits == 8; return 520; } NSString *NSColorSpaceFromDepth(int d) { return NSCalibratedRGBColorSpace; } NSString *const NSDeviceCMYKColorSpace = @"NSDeviceCMYKColorSpace", *const NSViewGlobalFrameDidChangeNotification = @"NSViewGlobalFrameDidChangeNotification";
NSInteger NSBitsPerPixelFromDepth(int d) { return 24; } NSInteger NSBitsPerSampleFromDepth(int d) { return 8; }

// Glass: the desktop has no part of a window that shows through, so it is a plain area.
@interface NSVisualEffectView : NSView @property NSInteger material, blendingMode, state, interiorBackgroundStyle; @property (getter=isEmphasized) BOOL emphasized; @property (retain) NSImage *maskImage; @end
@implementation NSVisualEffectView - (void)dealloc { [_maskImage release]; [super dealloc]; } @end

@class NSStatusBar, NSStatusBarButton;
// anyOS has no place for symbols of programs in its bar yet. A program gets an item that nobody sees.
@interface NSStatusItem : NSObject { NSStatusBarButton *_button; } @property CGFloat length; @property (retain) NSMenu *menu; @property (getter=isVisible) BOOL visible; @property NSUInteger behavior; @property (copy) NSString *autosaveName, *title, *toolTip; @property (retain) NSImage *image, *alternateImage; @property (assign) id target; @property SEL action; @property BOOL highlightMode; @property (assign) NSStatusBar *statusBar; @end
@interface NSStatusBarButton : NSButton @property BOOL appearsDisabled; @end
@implementation NSStatusBarButton @end
@implementation NSStatusItem - (BOOL)isEnabled { return [[self button] isEnabled]; } - (void)setEnabled:(BOOL)y { [[self button] setEnabled:y]; } - (NSStatusBarButton *)button { if (!_button) _button = [[NSStatusBarButton alloc] initWithFrame:NSMakeRect(0, 0, 22, 22)]; return _button; } - (NSInteger)sendActionOn:(NSUInteger)m { return 0; } - (void)popUpStatusItemMenu:(NSMenu *)m { } - (void)dealloc { [_button release]; [_menu release]; [_autosaveName release]; [_title release]; [_toolTip release]; [_image release]; [_alternateImage release]; [super dealloc]; } @end
@interface NSStatusBar : NSObject @end
@implementation NSStatusBar + (NSStatusBar *)systemStatusBar { static NSStatusBar *b; if (!b) b = [[NSStatusBar alloc] init]; return b; } - (NSStatusItem *)statusItemWithLength:(CGFloat)l { NSStatusItem *i = [[[NSStatusItem alloc] init] autorelease]; i.length = l; i.statusBar = self; return i; } - (void)removeStatusItem:(NSStatusItem *)i { } - (CGFloat)thickness { return 22; } - (BOOL)isVertical { return NO; } @end

@interface NSColorSampler : NSObject @end
@implementation NSColorSampler - (void)showSamplerWithSelectionHandler:(void (^)(NSColor *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ b(nil); }); } @end
@interface NSDraggingItem : NSObject @property NSRect draggingFrame; @property (retain) id item; @end
@implementation NSDraggingItem - (id)initWithPasteboardWriter:(id)w { if ((self = [super init])) self.item = w; return self; } - (void)setDraggingFrame:(NSRect)r contents:(id)c { self.draggingFrame = r; } - (void)dealloc { [_item release]; [super dealloc]; } @end
@interface NSImageSymbolConfiguration : NSObject @end
@implementation NSImageSymbolConfiguration + (id)configurationWithPointSize:(CGFloat)s weight:(CGFloat)w { return [[[self alloc] init] autorelease]; } + (id)configurationWithPointSize:(CGFloat)s weight:(CGFloat)w scale:(NSInteger)k { return [[[self alloc] init] autorelease]; } + (id)configurationWithScale:(NSInteger)k { return [[[self alloc] init] autorelease]; } + (id)configurationWithPaletteColors:(NSArray *)a { return [[[self alloc] init] autorelease]; } + (id)configurationWithHierarchicalColor:(NSColor *)c { return [[[self alloc] init] autorelease]; } + (id)configurationPreferringMonochrome { return [[[self alloc] init] autorelease]; } + (id)configurationPreferringMulticolor { return [[[self alloc] init] autorelease]; } - (id)configurationByApplyingConfiguration:(id)c { return self; } @end

// What toolkits of other systems ask of windows and views.
@implementation NSView (MXEToolkits)
// The number of such a rectangle is the address of its area. Zero is none.
- (NSInteger)addTrackingRect:(NSRect)r owner:(id)o userData:(void *)d assumeInside:(BOOL)y { NSTrackingArea *a = [[[NSTrackingArea alloc] initWithRect:r options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways owner:o userInfo:nil] autorelease]; [self addTrackingArea:a]; return (NSInteger)a; }
- (void)removeTrackingRect:(NSInteger)n { for (NSTrackingArea *a in [[[self trackingAreas] copy] autorelease]) if ((NSInteger)a == n) [self removeTrackingArea:a]; }
// Nothing is moved on the screen, so the target is drawn again.
- (void)scrollRect:(NSRect)r by:(NSSize)d { [self setNeedsDisplayInRect:NSUnionRect(r, NSOffsetRect(r, d.width, d.height))]; }
- (void)translateRectsNeedingDisplayInRect:(NSRect)r by:(NSSize)d { [self setNeedsDisplayInRect:NSOffsetRect(r, d.width, d.height)]; }
@end
@implementation NSWindow (MXEToolkits)
- (void)disableCursorRects { } - (void)enableCursorRects { } - (BOOL)areCursorRectsEnabled { return YES; }
// The desktop changes the size of windows and knows no fixed proportions.
- (NSSize)contentAspectRatio { return NSZeroSize; } - (void)setContentAspectRatio:(NSSize)s { } - (NSSize)aspectRatio { return NSZeroSize; } - (void)setAspectRatio:(NSSize)s { }
+ (BOOL)allowsAutomaticWindowTabbing { return NO; } + (void)setAllowsAutomaticWindowTabbing:(BOOL)y { }
@end
@implementation NSApplication (MXEToolkits)
- (void)arrangeInFront:(id)s { for (NSWindow *w in [self windows]) if ([w isVisible] && w != [self keyWindow]) [w orderFront:s]; [[self keyWindow] orderFront:s]; }
- (void)miniaturizeAll:(id)s { for (NSWindow *w in [self windows]) if ([w isVisible]) [w miniaturize:s]; }
- (void)hideOtherApplications:(id)s { } - (void)unhideAllApplications:(id)s { } - (void)orderFrontCharacterPalette:(id)s { } - (void)yieldActivationToApplication:(id)a { }
@end
@implementation NSRunningApplication (MXEToolkits)
- (BOOL)activateFromApplication:(NSRunningApplication *)a options:(NSUInteger)o { return [self activateWithOptions:o]; }
@end
@implementation NSEvent (MXEToolkits)
+ (BOOL)isMouseCoalescingEnabled { return YES; } + (void)setMouseCoalescingEnabled:(BOOL)y { }
@end
NAME(NSGeneralPboard, "Apple CFPasteboard general") NAME(NSDragPboard, "Apple CFPasteboard drag")
