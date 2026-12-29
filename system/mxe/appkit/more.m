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
SAME(NSApplicationWillBecomeActiveNotification) SAME(NSWindowDidChangeOcclusionStateNotification) SAME(NSWindowDidChangeScreenProfileNotification) SAME(NSWindowWillEnterFullScreenNotification) SAME(NSWindowWillExitFullScreenNotification) SAME(NSWindowWillMoveNotification) SAME(NSWorkspaceScreensDidSleepNotification) SAME(NSWorkspaceScreensDidWakeNotification) SAME(NSApplicationWillResignActiveNotification) SAME(NSFontSetChangedNotification) SAME(NSMenuDidBeginTrackingNotification) SAME(NSPreferredScrollerStyleDidChangeNotification) SAME(NSSystemColorsDidChangeNotification) SAME(NSTextInputContextKeyboardSelectionDidChangeNotification) SAME(NSWindowDidChangeBackingPropertiesNotification) SAME(NSWindowDidChangeScreenNotification) SAME(NSWindowDidEndLiveResizeNotification) SAME(NSWindowDidEnterFullScreenNotification) SAME(NSWindowDidExitFullScreenNotification) SAME(NSWindowWillStartLiveResizeNotification) SAME(NSWorkspaceApplicationKey) SAME(NSWorkspaceDidActivateApplicationNotification) SAME(NSWorkspaceDidDeactivateApplicationNotification) SAME(NSWorkspaceSessionDidResignActiveNotification)

// Nobody reads the screen to the user yet, so announcements go nowhere.
NAME(NSAccessibilityBackgroundColorTextAttribute, "AXBackgroundColor") NAME(NSAccessibilityColumnsAttribute, "AXColumns") NAME(NSAccessibilityContentsAttribute, "AXContents") NAME(NSAccessibilityCreatedNotification, "AXCreated") NAME(NSAccessibilityDialogSubrole, "AXDialog")
NAME(NSAccessibilityDisclosingAttribute, "AXDisclosing") NAME(NSAccessibilityEnabledAttribute, "AXEnabled") NAME(NSAccessibilityExpandedAttribute, "AXExpanded") NAME(NSAccessibilityFontFamilyKey, "AXFontFamily") NAME(NSAccessibilityFontNameKey, "AXFontName")
NAME(NSAccessibilityFontSizeKey, "AXFontSize") NAME(NSAccessibilityFontTextAttribute, "AXFont") NAME(NSAccessibilityForegroundColorTextAttribute, "AXForegroundColor") NAME(NSAccessibilityHelpAttribute, "AXHelp") NAME(NSAccessibilityHorizontalOrientationValue, "AXHorizontalOrientation")
NAME(NSAccessibilityHorizontalScrollBarAttribute, "AXHorizontalScrollBar") NAME(NSAccessibilityIdentifierAttribute, "AXIdentifier") NAME(NSAccessibilityMaxValueAttribute, "AXMaxValue") NAME(NSAccessibilityMinValueAttribute, "AXMinValue") NAME(NSAccessibilityMisspelledTextAttribute, "AXMisspelled")
NAME(NSAccessibilityMovedNotification, "AXMoved") NAME(NSAccessibilityNumberOfCharactersAttribute, "AXNumberOfCharacters") NAME(NSAccessibilityOrientationAttribute, "AXOrientation") NAME(NSAccessibilityOutlineRowSubrole, "AXOutlineRow") NAME(NSAccessibilityParentAttribute, "AXParent")
NAME(NSAccessibilityPickAction, "AXPick") NAME(NSAccessibilityPositionAttribute, "AXPosition") NAME(NSAccessibilityRTFForRangeParameterizedAttribute, "AXRTFForRange") NAME(NSAccessibilityRadioGroupRole, "AXRadioGroup") NAME(NSAccessibilityRangeForIndexParameterizedAttribute, "AXRangeForIndex")
NAME(NSAccessibilityResizedNotification, "AXResized") NAME(NSAccessibilityRoleAttribute, "AXRole") NAME(NSAccessibilityRoleDescriptionAttribute, "AXRoleDescription") NAME(NSAccessibilityRowCountChangedNotification, "AXRowCountChanged") NAME(NSAccessibilityRowsAttribute, "AXRows")
NAME(NSAccessibilityScrollAreaRole, "AXScrollArea") NAME(NSAccessibilitySelectedAttribute, "AXSelected") NAME(NSAccessibilitySelectedChildrenAttribute, "AXSelectedChildren") NAME(NSAccessibilitySelectedChildrenChangedNotification, "AXSelectedChildrenChanged") NAME(NSAccessibilitySelectedTextAttribute, "AXSelectedText")
NAME(NSAccessibilityServesAsTitleForUIElementsAttribute, "AXServesAsTitleForUIElements") NAME(NSAccessibilityShadowTextAttribute, "AXShadow") NAME(NSAccessibilitySharedCharacterRangeAttribute, "AXSharedCharacterRange") NAME(NSAccessibilitySharedTextUIElementsAttribute, "AXSharedTextUIElements") NAME(NSAccessibilitySizeAttribute, "AXSize")
NAME(NSAccessibilityStrikethroughTextAttribute, "AXStrikethrough") NAME(NSAccessibilitySuperscriptTextAttribute, "AXSuperscript") NAME(NSAccessibilitySystemDialogSubrole, "AXSystemDialog") NAME(NSAccessibilityTabsAttribute, "AXTabs") NAME(NSAccessibilityTextLinkSubrole, "AXTextLink")
NAME(NSAccessibilityTitleUIElementAttribute, "AXTitleUIElement") NAME(NSAccessibilityTopLevelUIElementAttribute, "AXTopLevelUIElement") NAME(NSAccessibilityUnderlineColorTextAttribute, "AXUnderlineColor") NAME(NSAccessibilityUnderlineTextAttribute, "AXUnderline") NAME(NSAccessibilityUnknownSubrole, "AXUnknown")
NAME(NSAccessibilityVerticalOrientationValue, "AXVerticalOrientation") NAME(NSAccessibilityVerticalScrollBarAttribute, "AXVerticalScrollBar") NAME(NSAccessibilityVisibleCharacterRangeAttribute, "AXVisibleCharacterRange") NAME(NSAccessibilityVisibleNameKey, "AXVisibleName") NAME(NSAccessibilityWindowAttribute, "AXWindow")
NSString *NSAccessibilityActionDescription(NSString *a) { return [a hasPrefix:@"AX"] ? [[a substringFromIndex:2] lowercaseString] : a; }
void NSAccessibilityPostNotification(id e, NSString *n) { } void NSAccessibilityPostNotificationWithUserInfo(id e, NSString *n, NSDictionary *d) { } 
id NSAccessibilityUnignoredAncestor(id e) { return e; } id NSAccessibilityUnignoredDescendant(id e) { return e; } NSArray *NSAccessibilityUnignoredChildren(NSArray *a) { return a; } NSArray *NSAccessibilityUnignoredChildrenForOnlyChild(id e) { return e ? [NSArray arrayWithObject:e] : [NSArray array]; }
int NSBestDepth(NSString *s, NSInteger bits, NSInteger all, BOOL flat, BOOL *exact) { if (exact) *exact = bits == 8; return 520; } NSString *NSColorSpaceFromDepth(int d) { return NSCalibratedRGBColorSpace; } NSString *const NSDeviceCMYKColorSpace = @"NSDeviceCMYKColorSpace", *const NSViewGlobalFrameDidChangeNotification = @"NSViewGlobalFrameDidChangeNotification";
NSInteger NSBitsPerPixelFromDepth(int d) { return 24; } NSInteger NSBitsPerSampleFromDepth(int d) { return 8; }

// Glass: the desktop has no part of a window that shows through, so it is a plain area.
@interface NSVisualEffectView : NSView @property NSInteger material, blendingMode, state, interiorBackgroundStyle; @property (getter=isEmphasized) BOOL emphasized; @property (retain) NSImage *maskImage; @end
@implementation NSVisualEffectView - (void)dealloc { [_maskImage release]; [super dealloc]; } @end
@interface NSGlassEffectView : NSView @property (nonatomic, retain) NSView *contentView; @property (nonatomic) CGFloat cornerRadius; @property (nonatomic, copy) NSColor *tintColor; @property (nonatomic) NSInteger style; @end
@implementation NSGlassEffectView
- (void)dealloc { [_contentView release]; [_tintColor release]; [super dealloc]; }
- (void)setContentView:(NSView *)v { if (v == _contentView) return; [_contentView removeFromSuperview]; [_contentView release]; _contentView = [v retain]; if (!v) return; [v setFrame:[self bounds]]; [v setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:v]; }
@end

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
// The title bar stays reachable, everything else is the choice of the program.
- (NSRect)constrainFrameRect:(NSRect)r toScreen:(NSScreen *)s {
  if (!s || !([self styleMask] & NSWindowStyleMaskTitled)) return r;
  const CGFloat top = NSMaxY([s visibleFrame]); if (NSMaxY(r) > top) r.origin.y = top - r.size.height;
  return r;
}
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

// Spelling: there are no dictionaries, so every text is right.
@interface NSSpellChecker : NSObject @end
@implementation NSSpellChecker
+ (id)sharedSpellChecker { static id c; if (!c) c = [[self alloc] init]; return c; } + (BOOL)sharedSpellCheckerExists { return YES; } + (NSInteger)uniqueSpellDocumentTag { static NSInteger n; return ++n; } - (void)closeSpellDocumentWithTag:(NSInteger)t { }
- (NSArray *)availableLanguages { return [NSArray array]; } - (NSArray *)userPreferredLanguages { return [NSArray array]; } - (NSString *)language { return @"en"; } - (BOOL)setLanguage:(NSString *)l { return NO; } - (BOOL)automaticallyIdentifiesLanguages { return NO; } - (void)setAutomaticallyIdentifiesLanguages:(BOOL)y { }
- (NSRange)checkSpellingOfString:(NSString *)s startingAt:(NSInteger)i { return NSMakeRange(NSNotFound, 0); } - (NSRange)checkSpellingOfString:(NSString *)s startingAt:(NSInteger)i language:(NSString *)l wrap:(BOOL)w inSpellDocumentWithTag:(NSInteger)t wordCount:(NSInteger *)n { if (n) *n = -1; return NSMakeRange(NSNotFound, 0); }
- (NSArray *)guessesForWordRange:(NSRange)r inString:(NSString *)s language:(NSString *)l inSpellDocumentWithTag:(NSInteger)t { return nil; } - (NSArray *)completionsForPartialWordRange:(NSRange)r inString:(NSString *)s language:(NSString *)l inSpellDocumentWithTag:(NSInteger)t { return nil; }
- (BOOL)hasLearnedWord:(NSString *)w { return NO; } - (void)learnWord:(NSString *)w { } - (void)unlearnWord:(NSString *)w { } - (void)ignoreWord:(NSString *)w inSpellDocumentWithTag:(NSInteger)t { } - (NSArray *)ignoredWordsInSpellDocumentWithTag:(NSInteger)t { return nil; }
@end
@implementation NSWindow (Asked)
// Front to back, of this program only.
+ (NSArray *)windowNumbersWithOptions:(NSUInteger)o { NSMutableArray *a = [NSMutableArray array]; for (NSWindow *w in [NSApp orderedWindows]) [a addObject:[NSNumber numberWithInteger:[w windowNumber]]]; return a; }
- (void)setDynamicDepthLimit:(BOOL)y { } - (BOOL)hasDynamicDepthLimit { return NO; } - (void)setDepthLimit:(int)d { } - (int)depthLimit { return 0; } - (BOOL)inLiveResize { return NO; } - (NSDictionary *)deviceDescription { NSScreen *s = [self screen]; return [(s ? s : [NSScreen mainScreen]) deviceDescription]; }
@end
@implementation NSView (Asked)
- (void)displayRect:(NSRect)r { [self setNeedsDisplayInRect:r]; [self displayIfNeeded]; }
// Drawing outside of `drawRect:` has no surface here, only the colors can be asked for.
- (void)lockFocus { [NSGraphicsContext saveGraphicsState]; } - (BOOL)lockFocusIfCanDraw { if (![self window]) return NO; [self lockFocus]; return YES; } - (void)unlockFocus { [NSGraphicsContext restoreGraphicsState]; }
@end
@implementation NSColor (Asked)
+ (NSColor *)colorWithDisplayP3Red:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a { return [self colorWithSRGBRed:r green:g blue:b alpha:a]; } // colours are not matched
- (NSColor *)colorUsingColorSpaceName:(NSString *)n device:(NSDictionary *)d { return [self colorUsingColorSpaceName:n]; } + (NSColor *)selectedMenuItemColor { return [self selectedContentBackgroundColor]; }
@end
@implementation NSImage (Asked)
- (CGFloat)recommendedLayerContentsScale:(CGFloat)s { return s > 0 ? s : [[NSScreen mainScreen] backingScaleFactor]; }
- (id)layerContentsForContentsScale:(CGFloat)s { return self; } // a layer takes the picture itself
@end
@implementation NSButton (Asked)
- (BOOL)imageHugsTitle { return NO; } - (void)setImageHugsTitle:(BOOL)y {}
- (NSColor *)bezelColor { return objc_getAssociatedObject(self, @selector(bezelColor)); } - (void)setBezelColor:(NSColor *)c { objc_setAssociatedObject(self, @selector(bezelColor), c, OBJC_ASSOCIATION_RETAIN); }
@end
@implementation NSControl (Asked)
- (NSCell *)selectedCell { return [self cell]; }
@end
@implementation NSMenuItem (Asked)
// The menus of the desktop draw their own marks.
- (void)setOnStateImage:(NSImage *)i {} - (void)setMixedStateImage:(NSImage *)i {} - (void)setOffStateImage:(NSImage *)i {}
@end
@implementation NSMenu (Asked)
+ (BOOL)menuBarVisible { return YES; } + (void)setMenuBarVisible:(BOOL)y { } // the bar belongs to the desktop
@end
@implementation NSCell (Asked)
- (void)drawFocusRingMaskWithFrame:(NSRect)f inView:(NSView *)v { } - (NSRect)focusRingMaskBoundsForFrame:(NSRect)f inView:(NSView *)v { return NSZeroRect; }
@end
@implementation NSSpellChecker (Asked)
// Nothing is corrected, so no hint is ever on the screen.
+ (BOOL)isAutomaticTextReplacementEnabled { return NO; }
- (void)dismissCorrectionIndicatorForView:(NSView *)v { }
- (void)showCorrectionIndicatorOfType:(NSInteger)t primaryString:(NSString *)p alternativeStrings:(NSArray *)a forStringInRect:(NSRect)r view:(NSView *)v completionHandler:(void (^)(NSString *))done { if (done) done(nil); }
// The answer comes later and on another thread, so the program knows the number by then.
static NSInteger spelling_later(void (^answer)(NSInteger)) {
  static _Atomic NSInteger last; NSInteger number = ++last;
  if (answer) dispatch_async(dispatch_get_global_queue(0, 0), ^{ @autoreleasepool { answer(number); } });
  return number;
}
- (NSInteger)requestCheckingOfString:(NSString *)s range:(NSRange)r types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)tag completionHandler:(void (^)(NSInteger, NSArray *, id, NSInteger))done {
  return spelling_later(done ? ^(NSInteger number) { done(number, [NSArray array], nil, -1); } : (void (^)(NSInteger))nil);
}
- (NSInteger)requestCandidatesForSelectedRange:(NSRange)r inString:(NSString *)s types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)tag completionHandler:(void (^)(NSInteger, NSArray *))done {
  return spelling_later(done ? ^(NSInteger number) { done(number, [NSArray array]); } : (void (^)(NSInteger))nil);
}
- (NSArray *)checkString:(NSString *)s range:(NSRange)r types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)tag orthography:(id *)w wordCount:(NSInteger *)n { if (w) *w = nil; if (n) *n = -1; return [NSArray array]; }
// There is no window with suggestions either.
- (NSPanel *)spellingPanel { return nil; } - (void)updateSpellingPanelWithMisspelledWord:(NSString *)w { }
@end
