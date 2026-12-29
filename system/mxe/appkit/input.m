// Colour spaces, pointers, input methods, and the Touch Bar, which no
// computer with anyOS has: programs can fill it, nobody shows it.
#import "view.h"

@implementation NSColorSpace
static NSColorSpace *space(CFStringRef n) { static NSMutableDictionary *all; @synchronized([NSColorSpace class]) { if (!all) all = [[NSMutableDictionary alloc] init]; NSColorSpace *s = [all objectForKey:(id)n]; if (!s) { CGColorSpaceRef c = CGColorSpaceCreateWithName(n); if (!c) c = CGColorSpaceCreateDeviceRGB(); s = [[[NSColorSpace alloc] initWithCGColorSpace:c] autorelease]; CGColorSpaceRelease(c); [all setObject:s forKey:(id)n]; } return s; } }
#define SPACE(name, k) + (NSColorSpace *)name { return space(k); }
SPACE(sRGBColorSpace, kCGColorSpaceSRGB) SPACE(deviceRGBColorSpace, kCGColorSpaceSRGB) SPACE(genericRGBColorSpace, kCGColorSpaceGenericRGB) SPACE(displayP3ColorSpace, CFSTR("kCGColorSpaceDisplayP3")) SPACE(extendedSRGBColorSpace, CFSTR("kCGColorSpaceExtendedSRGB")) SPACE(adobeRGB1998ColorSpace, kCGColorSpaceAdobeRGB1998)
SPACE(deviceGrayColorSpace, kCGColorSpaceGenericGray) SPACE(genericGrayColorSpace, kCGColorSpaceGenericGray) SPACE(genericGamma22GrayColorSpace, CFSTR("kCGColorSpaceGenericGrayGamma2_2")) SPACE(deviceCMYKColorSpace, kCGColorSpaceGenericCMYK) SPACE(genericCMYKColorSpace, kCGColorSpaceGenericCMYK)
- (id)initWithCGColorSpace:(CGColorSpaceRef)s { if ((self = [super init])) _space = CGColorSpaceRetain(s); return self; } - (void)dealloc { CGColorSpaceRelease(_space); [super dealloc]; }
+ (BOOL)supportsSecureCoding { return YES; } - (void)encodeWithCoder:(NSCoder *)c { [c encodeInteger:[self numberOfColorComponents] forKey:@"NSID"]; }
- (id)initWithCoder:(NSCoder *)c { [self release]; NSInteger n = [c decodeIntegerForKey:@"NSID"]; return [n == 1 ? [NSColorSpace genericGrayColorSpace] : n == 4 ? [NSColorSpace genericCMYKColorSpace] : [NSColorSpace sRGBColorSpace] retain]; }
- (CGColorSpaceRef)CGColorSpace { return _space; } - (NSInteger)numberOfColorComponents { return (NSInteger)CGColorSpaceGetNumberOfComponents(_space); } - (NSInteger)colorSpaceModel { return CGColorSpaceGetModel(_space); }
- (NSString *)localizedName { return [(id)CGColorSpaceCopyName(_space) autorelease]; } - (NSData *)ICCProfileData { return [(id)CGColorSpaceCopyICCData(_space) autorelease]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSColorSpace class]] && CFEqual(_space, [o CGColorSpace])); } - (NSUInteger)hash { return CFHash(_space); }
@end
@implementation NSColor (NSColorSpaces)
+ (NSColor *)colorWithColorSpace:(NSColorSpace *)s components:(const CGFloat *)c count:(NSInteger)n { if (n != [s numberOfColorComponents] + 1) [NSException raise:NSInvalidArgumentException format:@"a colour of this space has %ld components", (long)[s numberOfColorComponents] + 1]; if (n == 2) return [self colorWithWhite:c[0] alpha:c[1]]; if (n == 4) return [self colorWithSRGBRed:c[0] green:c[1] blue:c[2] alpha:c[3]]; CGColorRef k = CGColorCreate([s CGColorSpace], c); NSColor *r = [self colorWithCGColor:k]; CGColorRelease(k); return r; }
- (NSColor *)colorUsingColorSpace:(NSColorSpace *)s { return [self colorUsingColorSpaceName:[s numberOfColorComponents] == 1 ? NSCalibratedWhiteColorSpace : NSCalibratedRGBColorSpace]; }
- (NSColorSpace *)colorSpace { return CGColorSpaceGetNumberOfComponents(CGColorGetColorSpace([self CGColor])) == 1 ? [NSColorSpace genericGrayColorSpace] : [NSColorSpace sRGBColorSpace]; }
@end

// The desktop has no pointers for a program to choose yet, so only the
// program notices.
@implementation NSCursor
static NSCursor *current; static NSMutableArray *pushed;
#define CURSOR(name) + (NSCursor *)name { static NSCursor *c; if (!c) c = [[self alloc] initWithImage:nil hotSpot:NSZeroPoint]; return c; }
CURSOR(arrowCursor) CURSOR(IBeamCursor) CURSOR(pointingHandCursor) CURSOR(closedHandCursor) CURSOR(openHandCursor) CURSOR(resizeLeftCursor) CURSOR(resizeRightCursor) CURSOR(resizeLeftRightCursor) CURSOR(resizeUpCursor) CURSOR(resizeDownCursor) CURSOR(resizeUpDownCursor) CURSOR(crosshairCursor) CURSOR(disappearingItemCursor) CURSOR(operationNotAllowedCursor) CURSOR(dragLinkCursor) CURSOR(dragCopyCursor) CURSOR(contextualMenuCursor) CURSOR(IBeamCursorForVerticalLayout)
+ (NSCursor *)currentCursor { return current ? current : [self arrowCursor]; } + (NSCursor *)currentSystemCursor { return [self currentCursor]; }
- (id)initWithImage:(NSImage *)i hotSpot:(NSPoint)p { if ((self = [super init])) { _image = [i retain]; _spot = p; } return self; } - (void)dealloc { [_image release]; [super dealloc]; }
+ (BOOL)supportsSecureCoding { return YES; } - (void)encodeWithCoder:(NSCoder *)c { [c encodePoint:_spot forKey:@"NSHotSpot"]; } - (id)initWithCoder:(NSCoder *)c { return [self initWithImage:nil hotSpot:[c decodePointForKey:@"NSHotSpot"]]; }
- (NSImage *)image { return _image; } - (NSPoint)hotSpot { return _spot; }
- (void)set { [self retain]; [current release]; current = self; }
- (void)push { if (!pushed) pushed = [[NSMutableArray alloc] init]; [pushed addObject:[NSCursor currentCursor]]; [self set]; } + (void)pop { NSCursor *c = [pushed lastObject]; if (c) { [c set]; [pushed removeLastObject]; } } - (void)pop { [NSCursor pop]; }
+ (void)hide {} + (void)unhide {} + (void)setHiddenUntilMouseMoves:(BOOL)y {}
@end
static void rects(NSView *v, SEL what) { [v performSelector:what]; for (NSView *s in [[[v subviews] copy] autorelease]) rects(s, what); }
@implementation NSWindow (NSCursorRects)
- (void)discardCursorRects { if ([self contentView]) rects([self contentView], _cmd); }
- (void)resetCursorRects { [self discardCursorRects]; if ([self contentView]) rects([self contentView], _cmd); }
@end
@implementation NSView (NSCursorRects)
- (void)addCursorRect:(NSRect)r cursor:(NSCursor *)c {} - (void)removeCursorRect:(NSRect)r cursor:(NSCursor *)c {} - (void)discardCursorRects {} - (void)resetCursorRects {}
@end

// The desktop composes characters. What arrives here is finished text.
@implementation NSTextInputContext @synthesize acceptsGlyphInfo, allowedInputSourceLocales, keyboardInputSources, selectedKeyboardInputSource;
+ (NSTextInputContext *)currentInputContext { NSResponder *r = [[NSApp keyWindow] firstResponder]; return [r isKindOfClass:[NSView class]] ? [(NSView *)r inputContext] : nil; }
- (id)initWithClient:(id)c { if ((self = [super init])) _client = c; return self; } - (void)dealloc { [allowedInputSourceLocales release]; [keyboardInputSources release]; [selectedKeyboardInputSource release]; [super dealloc]; } - (id)client { return _client; }
- (void)activate {} - (void)deactivate {} - (void)invalidateCharacterCoordinates {} 
// Keys arrive with their characters, so there is no conversion to give up. The program is
// not told: many call this from their own unmarkText.
- (void)discardMarkedText {}
- (BOOL)handleEvent:(NSEvent *)e { if ([e type] != NSEventTypeKeyDown) return NO; [_client interpretKeyEvents:[NSArray arrayWithObject:e]]; return YES; }
@end
static char context_key, bar_key;
@implementation NSView (NSInputContext)
- (NSTextInputContext *)inputContext { if (![self respondsToSelector:@selector(insertText:replacementRange:)]) return nil; NSTextInputContext *c = objc_getAssociatedObject(self, &context_key); if (!c) { c = [[[NSTextInputContext alloc] initWithClient:self] autorelease]; objc_setAssociatedObject(self, &context_key, c, OBJC_ASSOCIATION_RETAIN); } return c; }
@end

// Programs derive from it for text views of their own. Lines are laid out by CoreText.
@implementation NSTypesetter @end
@implementation NSATSTypesetter + (NSATSTypesetter *)sharedTypesetter { static NSATSTypesetter *t; if (!t) t = [[self alloc] init]; return t; } @end

NAMED(NSTouchBarItemIdentifierCharacterPicker, "NSTouchBarItemIdentifierCharacterPicker") NAMED(NSTouchBarItemIdentifierFixedSpaceLarge, "NSTouchBarItemIdentifierFixedSpaceLarge") NAMED(NSTouchBarItemIdentifierFixedSpaceSmall, "NSTouchBarItemIdentifierFixedSpaceSmall")
NAMED(NSTouchBarItemIdentifierFlexibleSpace, "NSTouchBarItemIdentifierFlexibleSpace") NAMED(NSTouchBarItemIdentifierOtherItemsProxy, "NSTouchBarItemIdentifierOtherItemsProxy")
@implementation NSTouchBarItem @synthesize visibilityPriority, customizationLabel;
- (id)initWithIdentifier:(NSString *)i { if ((self = [super init])) _identifier = [i copy]; return self; } - (void)dealloc { [_identifier release]; [customizationLabel release]; [super dealloc]; } - (NSString *)identifier { return _identifier; } - (NSView *)view { return nil; }
@end
@implementation NSCustomTouchBarItem @synthesize view; - (void)dealloc { [view release]; [super dealloc]; } @end
@implementation NSPopoverTouchBarItem @synthesize popoverTouchBar, collapsedRepresentation, collapsedRepresentationImage, collapsedRepresentationLabel, showsCloseButton;
- (void)dealloc { [popoverTouchBar release]; [collapsedRepresentation release]; [collapsedRepresentationImage release]; [collapsedRepresentationLabel release]; [super dealloc]; }
@end
@implementation NSTouchBar @synthesize defaultItemIdentifiers, customizationAllowedItemIdentifiers, customizationIdentifier, templateItems, principalItemIdentifier, delegate;
- (void)dealloc { [defaultItemIdentifiers release]; [customizationAllowedItemIdentifiers release]; [customizationIdentifier release]; [templateItems release]; [principalItemIdentifier release]; [super dealloc]; }
@end
@implementation NSResponder (NSTouchBarProvider)
- (NSTouchBar *)touchBar { return objc_getAssociatedObject(self, &bar_key); } - (void)setTouchBar:(NSTouchBar *)b { objc_setAssociatedObject(self, &bar_key, b, OBJC_ASSOCIATION_RETAIN); } - (NSTouchBar *)makeTouchBar { return nil; }
@end

// The keys of the user, which MacVim asks for by its private name.
@interface NSKeyBindingManager : NSObject @end
@implementation NSKeyBindingManager + (id)sharedKeyBindingManager { static id m; if (!m) m = [[self alloc] init]; return m; } - (id)dictionary { return [NSDictionary dictionary]; } - (void)setDictionary:(id)d {} @end
const double NSAppKitVersionNumber = 2487.7;
NAMED(NSPasteboardNameFind, "Apple CFPasteboard find") NAMED(NSApplicationDidChangeScreenParametersNotification, "NSApplicationDidChangeScreenParametersNotification") NAMED(NSFontFixedAdvanceAttribute, "NSCTFontFixedAdvanceAttribute")
@interface NSGraphicsContext (Transform) - (void)_transform:(CGAffineTransform)t; @end
@interface NSAffineTransform (NSAppKitAdditions) - (void)concat; - (void)set; @end
@implementation NSAffineTransform (NSAppKitAdditions)
- (void)concat { NSAffineTransformStruct m = [self transformStruct]; CGContextConcatCTM([[NSGraphicsContext currentContext] CGContext], CGAffineTransformMake(m.m11, m.m12, m.m21, m.m22, m.tX, m.tY)); }
- (void)set { NSAffineTransformStruct m = [self transformStruct]; [[NSGraphicsContext currentContext] _transform:CGAffineTransformMake(m.m11, m.m12, m.m21, m.m22, m.tX, m.tY)]; }
@end

// ---- Smaller parts of classes that live elsewhere

@interface MXEWatcher : NSObject { @public NSEventMask _mask; NSEvent *(^_block)(NSEvent *); } @end
@implementation MXEWatcher - (void)dealloc { [_block release]; [super dealloc]; } @end
@implementation NSEvent (NSMonitors)
static NSMutableArray *watchers;
+ (id)addLocalMonitorForEventsMatchingMask:(NSEventMask)m handler:(NSEvent *(^)(NSEvent *))b { MXEWatcher *w = [[[MXEWatcher alloc] init] autorelease]; w->_mask = m; w->_block = [b copy]; if (!watchers) watchers = [[NSMutableArray alloc] init]; [watchers addObject:w]; return w; }
// A program learns nothing about the events of others.
+ (id)addGlobalMonitorForEventsMatchingMask:(NSEventMask)m handler:(void (^)(NSEvent *))b { return [[[MXEWatcher alloc] init] autorelease]; }
+ (void)removeMonitor:(id)m { [watchers removeObjectIdenticalTo:m]; }
+ (NSEvent *)_watched:(NSEvent *)e { if (e->_type > 63) return e; for (MXEWatcher *w in [NSArray arrayWithArray:watchers]) if (w->_mask >> e->_type & 1 && !(e = w->_block(e))) return nil; return e; }
@end

static char file_key, address_key, step_key, move_key, corner_key, clip_key, alpha_key;
#define KEPT_NUMBER(type, get, set, key, value, make) - (type)get { NSNumber *n = objc_getAssociatedObject(self, &key); return (type)[n value]; } - (void)set:(type)v { objc_setAssociatedObject(self, &key, make, OBJC_ASSOCIATION_RETAIN); }
@implementation NSWindow (NSMoreOfWindows)
- (BOOL)validateMenuItem:(NSMenuItem *)i { SEL a = i.action; if (a == @selector(undo:) || a == @selector(redo:)) return undo_item(i, [self undoManager]); NSWindowStyleMask m = [self styleMask]; return a == @selector(performClose:) ? (m & NSWindowStyleMaskClosable) != 0 : a == @selector(performMiniaturize:) || a == @selector(miniaturize:) ? (m & NSWindowStyleMaskMiniaturizable) != 0 : a == @selector(performZoom:) || a == @selector(zoom:) ? (m & NSWindowStyleMaskResizable) != 0 : YES; }
- (NSString *)representedFilename { NSString *s = objc_getAssociatedObject(self, &file_key); return s ? s : @""; } - (void)setRepresentedFilename:(NSString *)s { objc_setAssociatedObject(self, &file_key, s, OBJC_ASSOCIATION_COPY); }
- (NSURL *)representedURL { return objc_getAssociatedObject(self, &address_key); } - (void)setRepresentedURL:(NSURL *)u { objc_setAssociatedObject(self, &address_key, u, OBJC_ASSOCIATION_COPY); [self setRepresentedFilename:[u isFileURL] ? [u path] : nil]; }
- (NSSize)contentResizeIncrements { NSValue *v = objc_getAssociatedObject(self, &step_key); return v ? [v sizeValue] : NSMakeSize(1, 1); } - (void)setContentResizeIncrements:(NSSize)s { objc_setAssociatedObject(self, &step_key, [NSValue valueWithSize:s], OBJC_ASSOCIATION_RETAIN); } - (NSSize)resizeIncrements { return [self contentResizeIncrements]; } - (void)setResizeIncrements:(NSSize)s { [self setContentResizeIncrements:s]; }
KEPT_NUMBER(NSInteger, animationBehavior, setAnimationBehavior, move_key, integerValue, [NSNumber numberWithInteger:v]) KEPT_NUMBER(BOOL, showsResizeIndicator, setShowsResizeIndicator, corner_key, boolValue, [NSNumber numberWithBool:v])
@end
@implementation NSView (NSMoreOfViews)
KEPT_NUMBER(BOOL, clipsToBounds, setClipsToBounds, clip_key, boolValue, [NSNumber numberWithBool:v])
- (BOOL)inLiveResize { return NO; } - (NSInteger)userInterfaceLayoutDirection { return 0; } - (NSEdgeInsets)safeAreaInsets { return (NSEdgeInsets){0, 0, 0, 0}; }
// Without layers a view is there or not.
- (CGFloat)alphaValue { NSNumber *n = objc_getAssociatedObject(self, &alpha_key); return n ? [n doubleValue] : 1; } - (void)setAlphaValue:(CGFloat)a { objc_setAssociatedObject(self, &alpha_key, [NSNumber numberWithDouble:a], OBJC_ASSOCIATION_RETAIN); control_set(self, SET_VISIBLE, a > 0 && ![self isHidden]); }
- (NSRect)backingAlignedRect:(NSRect)r options:(NSUInteger)o { return NSIntegralRect(r); }
// Hints for parts of a view that draws by itself are not shown yet.
- (NSInteger)addToolTipRect:(NSRect)r owner:(id)o userData:(void *)d { static NSInteger n; return ++n; } - (void)removeToolTip:(NSInteger)t {} - (void)removeAllToolTips {}
@end
@implementation NSColor (NSColorComponents)
- (NSInteger)numberOfComponents { return (NSInteger)CGColorGetNumberOfComponents([self CGColor]); } - (void)getComponents:(CGFloat *)c { memcpy(c, CGColorGetComponents([self CGColor]), (size_t)[self numberOfComponents] * sizeof *c); }
@end
@implementation NSApplication (NSMoreOfApplications)
- (void)registerServicesMenuSendTypes:(NSArray *)s returnTypes:(NSArray *)r {} - (void)registerUserInterfaceItemSearchHandler:(id)h {} - (void)unregisterUserInterfaceItemSearchHandler:(id)h {} - (void)replyToOpenOrPrint:(NSUInteger)r {}
- (NSUInteger)presentationOptions { return 0; } - (void)setPresentationOptions:(NSUInteger)o {} - (void)disableRelaunchOnLogin {} - (void)enableRelaunchOnLogin {} - (void)changeWindowsItem:(NSWindow *)w title:(NSString *)t filename:(BOOL)f {} - (NSInteger)userInterfaceLayoutDirection { return 0; }
- (void)orderFrontStandardAboutPanelWithOptions:(NSDictionary *)o { [self orderFrontStandardAboutPanel:nil]; }
@end
@implementation NSClipView (NSMoreOfClipViews) - (BOOL)postsBoundsChangedNotifications { return YES; } - (void)setPostsBoundsChangedNotifications:(BOOL)y {} @end
@implementation NSScrollView (NSElasticity) - (NSInteger)verticalScrollElasticity { return 1; } - (void)setVerticalScrollElasticity:(NSInteger)e {} - (NSInteger)horizontalScrollElasticity { return 1; } - (void)setHorizontalScrollElasticity:(NSInteger)e {} - (BOOL)usesPredominantAxisScrolling { return YES; } - (void)setUsesPredominantAxisScrolling:(BOOL)y {} @end
@implementation NSWindowController (NSPlaces) - (BOOL)shouldCascadeWindows { return YES; } - (void)setShouldCascadeWindows:(BOOL)y {} - (NSString *)windowFrameAutosaveName { return [[self window] frameAutosaveName]; } - (void)setWindowFrameAutosaveName:(NSString *)n { [[self window] setFrameAutosaveName:n]; } @end
@implementation NSMenu (MXENames) - (void)_setMenuName:(NSString *)n {} @end
@implementation NSCursor (NSDirections)
CURSOR(zoomInCursor) CURSOR(zoomOutCursor)
+ (NSCursor *)columnResizeCursor { return [self resizeLeftRightCursor]; }
+ (NSCursor *)rowResizeCursor { return [self resizeUpDownCursor]; }
+ (NSCursor *)columnResizeCursorInDirections:(NSUInteger)d { return d == 1 ? [self resizeLeftCursor] : d == 2 ? [self resizeRightCursor] : [self resizeLeftRightCursor]; }
+ (NSCursor *)rowResizeCursorInDirections:(NSUInteger)d { return d == 1 ? [self resizeUpCursor] : d == 2 ? [self resizeDownCursor] : [self resizeUpDownCursor]; }
@end
