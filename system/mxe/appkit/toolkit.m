// Methods that toolkits with their own widgets call on AppKit. Input comes
// from a mouse and a keyboard only, so pens and gestures are at rest.
#import "view.h"
#import "keyboard.h"
#import <objc/runtime.h>
#define NUMBER(type, get, set, make, first) - (type)get { NSNumber *n = objc_getAssociatedObject(self, @selector(get)); return n ? (type)[n doubleValue] : first; } - (void)set:(type)v { objc_setAssociatedObject(self, @selector(get), [NSNumber make:v], OBJC_ASSOCIATION_RETAIN); }

@implementation NSColor (NSToolkit)
- (NSColor *)colorUsingType:(NSInteger)t { return t == [self type] ? self : t ? nil : [self colorUsingColorSpace:[NSColorSpace sRGBColorSpace]]; }
+ (NSColor *)colorWithDeviceCyan:(CGFloat)c magenta:(CGFloat)m yellow:(CGFloat)y black:(CGFloat)k alpha:(CGFloat)a { return [self colorWithSRGBRed:(1 - c) * (1 - k) green:(1 - m) * (1 - k) blue:(1 - y) * (1 - k) alpha:a]; }
- (void)getCyan:(CGFloat *)c magenta:(CGFloat *)m yellow:(CGFloat *)y black:(CGFloat *)k alpha:(CGFloat *)a { NSColor *s = [self colorUsingColorSpace:[NSColorSpace sRGBColorSpace]]; CGFloat r = [s redComponent], g = [s greenComponent], b = [s blueComponent], d = 1 - fmax(r, fmax(g, b)), l = d < 1 ? 1 - d : 1; if (c) *c = (1 - r - d) / l; if (m) *m = (1 - g - d) / l; if (y) *y = (1 - b - d) / l; if (k) *k = d; if (a) *a = [s alphaComponent]; }
- (void)getWhite:(CGFloat *)w alpha:(CGFloat *)a { NSColor *s = [self colorUsingColorSpace:[NSColorSpace genericGrayColorSpace]]; if (w) *w = [s whiteComponent]; if (a) *a = [s alphaComponent]; }
// The older way to the colours of the system: the name is that of the method.
+ (NSColor *)colorWithCatalogName:(NSString *)list colorName:(NSString *)name {
  if (![list isEqualToString:@"System"] || ![name hasSuffix:@"Color"]) return nil; SEL s = NSSelectorFromString(name);
  id c = [self respondsToSelector:s] ? [self performSelector:s] : nil; return [c isKindOfClass:[NSColor class]] ? c : nil;
}
+ (NSArray *)alternatingContentBackgroundColors { return [NSArray arrayWithObjects:[self controlBackgroundColor], [[self labelColor] colorWithAlphaComponent:.05], nil]; } + (NSArray *)controlAlternatingRowBackgroundColors { return [self alternatingContentBackgroundColors]; }
- (NSColor *)highlightWithLevel:(CGFloat)k { return [self blendedColorWithFraction:k ofColor:[NSColor whiteColor]]; } - (NSColor *)shadowWithLevel:(CGFloat)k { return [self blendedColorWithFraction:k ofColor:[NSColor blackColor]]; }
@end

@implementation NSColorSpace (NSToolkit)
// Colours are not matched to a device: every profile is taken for sRGB.
- (id)initWithICCProfileData:(NSData *)d { CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); self = [self initWithCGColorSpace:s]; CGColorSpaceRelease(s); return self; }
@end

@implementation NSCursor (NSToolkit)
#define CURSOR(name) + (NSCursor *)name { static NSCursor *c; if (!c) c = [[self alloc] initWithImage:nil hotSpot:NSZeroPoint]; return c; }
CURSOR(busyButClickableCursor) CURSOR(_helpCursor) CURSOR(_windowResizeEastWestCursor) CURSOR(_windowResizeNorthSouthCursor) CURSOR(_windowResizeNorthEastSouthWestCursor) CURSOR(_windowResizeNorthWestSouthEastCursor)
+ (NSCursor *)frameResizeCursorFromPosition:(NSUInteger)p inDirections:(NSUInteger)d { return p == 1 || p == 4 ? [self _windowResizeNorthSouthCursor] : p == 2 || p == 8 ? [self _windowResizeEastWestCursor] : p == 3 || p == 12 ? [self _windowResizeNorthWestSouthEastCursor] : [self _windowResizeNorthEastSouthWestCursor]; }
@end

@implementation NSEvent (NSToolkit)
- (float)pressure { return _type == NSEventTypeLeftMouseDown || _type == NSEventTypeLeftMouseDragged ? 1 : 0; } - (NSInteger)stage { return _type == NSEventTypeLeftMouseDown; } - (NSPoint)tilt { return NSZeroPoint; } - (float)rotation { return 0; } - (float)tangentialPressure { return 0; } - (CGFloat)magnification { return 0; }
- (NSInteger)absoluteX { return 0; } - (NSInteger)absoluteY { return 0; } - (NSInteger)absoluteZ { return 0; } - (NSUInteger)buttonMask { return 0; } - (NSUInteger)deviceID { return 0; } - (NSUInteger)pointingDeviceID { return 0; } - (NSUInteger)pointingDeviceType { return 0; } - (NSUInteger)vendorPointingDeviceType { return 0; } - (unsigned long long)uniqueID { return 0; } - (NSUInteger)capabilityMask { return 0; } - (BOOL)isEnteringProximity { return NO; }
- (BOOL)isDirectionInvertedFromDevice { return NO; } - (NSSet *)touchesMatchingPhase:(NSUInteger)p inView:(NSView *)v { return [NSSet set]; } - (NSInteger)eventNumber { return _one; } - (NSTrackingArea *)trackingArea { return _area; } - (NSInteger)trackingNumber { return (NSInteger)_area; } // as addTrackingRect: gives it - (void *)userData { return NULL; }
- (NSString *)charactersByApplyingModifiers:(NSEventModifierFlags)f {
    if (self.type != NSEventTypeKeyDown && self.type != NSEventTypeKeyUp) return nil;
    unsigned code = self.keyCode;
    if (code == 48) return f & NSEventModifierFlagShift ? @"\x19" : @"\t";
    if (code >= 128 || !MXEKeys.layer[0][code]) return self.charactersIgnoringModifiers;
    UniChar c = layout_character(code, key_table(carbon_modifiers(f)));
    return c ? [NSString stringWithCharacters:&c length:1] : @"";
}
+ (NSTimeInterval)keyRepeatDelay { return .5; } + (NSTimeInterval)keyRepeatInterval { return .033; }
+ (NSEvent *)enterExitEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(id)c eventNumber:(NSInteger)n trackingNumber:(NSInteger)k userData:(void *)d { return [self otherEventWithType:t location:p modifierFlags:f timestamp:s windowNumber:w context:c subtype:0 data1:n data2:0]; }
@end

@interface NSView (NSBacking)
- (NSRect)convertRectToBacking:(NSRect)r;
@end
@implementation NSResponder (NSToolkit)
- (void)cursorUpdate:(NSEvent *)e {}
@end
@implementation NSView (NSToolkit)
NUMBER(NSUInteger, focusRingType, setFocusRingType, numberWithUnsignedInteger, 0) NUMBER(NSUInteger, allowedTouchTypes, setAllowedTouchTypes, numberWithUnsignedInteger, 0) NUMBER(BOOL, wantsExtendedDynamicRangeOpenGLSurface, setWantsExtendedDynamicRangeOpenGLSurface, numberWithBool, NO) NUMBER(BOOL, wantsBestResolutionOpenGLSurface, setWantsBestResolutionOpenGLSurface, numberWithBool, YES) NUMBER(BOOL, acceptsTouchEvents, setAcceptsTouchEvents, numberWithBool, NO) NUMBER(BOOL, wantsRestingTouches, setWantsRestingTouches, numberWithBool, NO)
- (NSSize)convertSizeToBacking:(NSSize)s { return [self convertRectToBacking:NSMakeRect(0, 0, s.width, s.height)].size; } - (NSSize)convertSizeFromBacking:(NSSize)s { NSSize k = [self convertSizeToBacking:NSMakeSize(1, 1)]; return NSMakeSize(s.width / k.width, s.height / k.height); } - (NSPoint)convertPointToBacking:(NSPoint)p { return [self convertRectToBacking:NSMakeRect(p.x, p.y, 0, 0)].origin; } - (NSPoint)convertPointFromBacking:(NSPoint)p { NSSize k = [self convertSizeToBacking:NSMakeSize(1, 1)]; return NSMakePoint(p.x / k.width, p.y / k.height); }
- (NSView *)nextValidKeyView { NSView *v = [self nextKeyView]; for (int i = 0; v && v != self && i < 1000 && ![v acceptsFirstResponder]; i++) v = [v nextKeyView]; return v == self ? nil : v; } - (NSView *)previousValidKeyView { return nil; }
@end

@implementation NSWindow (NSToolkit)
NUMBER(NSInteger, tabbingMode, setTabbingMode, numberWithInteger, 0) NUMBER(NSInteger, windowTitlebarLayoutDirection, setWindowTitlebarLayoutDirection, numberWithInteger, 0)
NUMBER(NSUInteger, sharingType, setSharingType, numberWithUnsignedInteger, 1) - (void)setColorSpace:(NSColorSpace *)s {}
- (void)performWindowDragWithEvent:(NSEvent *)e {} - (CGFloat)contentBorderThicknessForEdge:(NSRectEdge)e { return 0; } - (void)setContentBorderThickness:(CGFloat)t forEdge:(NSRectEdge)e {} - (void)invalidateCursorRectsForView:(NSView *)v {} - (void)setTitleWithRepresentedFilename:(NSString *)f { [self setRepresentedFilename:f]; [self setTitle:[f lastPathComponent]]; }
NUMBER(BOOL, preventsApplicationTerminationWhenModal, setPreventsApplicationTerminationWhenModal, numberWithBool, YES) NUMBER(BOOL, showsToolbarButton, setShowsToolbarButton, numberWithBool, YES)
- (NSString *)tabbingIdentifier { return objc_getAssociatedObject(self, @selector(tabbingIdentifier)); } - (void)setTabbingIdentifier:(NSString *)i { objc_setAssociatedObject(self, @selector(tabbingIdentifier), i, OBJC_ASSOCIATION_COPY); }
// The dock of anyOS shows the title of the window.
- (NSString *)miniwindowTitle { return objc_getAssociatedObject(self, @selector(miniwindowTitle)) ?: self.title; }
- (void)setMiniwindowTitle:(NSString *)t { objc_setAssociatedObject(self, @selector(miniwindowTitle), t, OBJC_ASSOCIATION_COPY_NONATOMIC); }
- (NSImage *)miniwindowImage { return objc_getAssociatedObject(self, @selector(miniwindowImage)); } - (void)setMiniwindowImage:(NSImage *)i { objc_setAssociatedObject(self, @selector(miniwindowImage), i, OBJC_ASSOCIATION_RETAIN); }
+ (CGFloat)minFrameWidthWithTitle:(NSString *)t styleMask:(NSWindowStyleMask)m { return ceil([t sizeWithAttributes:[NSDictionary dictionaryWithObject:[NSFont boldSystemFontOfSize:13] forKey:NSFontAttributeName]].width) + (m & NSWindowStyleMaskTitled ? 120 : 0); }
@end

@implementation NSApplication (NSToolkit)
- (BOOL)validateMenuItem:(NSMenuItem *)i { return YES; } - (NSMenu *)menu { return [self mainMenu]; } - (void)setMenu:(NSMenu *)m { [self setMainMenu:m]; }
- (BOOL)isFullKeyboardAccessEnabled { return YES; }
- (void)enumerateWindowsWithOptions:(NSInteger)o usingBlock:(void (^)(NSWindow *, BOOL *))b { BOOL stop = NO; for (NSWindow *w in [self orderedWindows]) { b(w, &stop); if (stop) return; } }
@end

@implementation NSMenu (NSToolkit)
- (NSFont *)font { NSFont *f = objc_getAssociatedObject(self, @selector(font)); return f ? f : [NSFont systemFontOfSize:13]; } - (void)setFont:(NSFont *)f { objc_setAssociatedObject(self, @selector(font), f, OBJC_ASSOCIATION_RETAIN); }
NUMBER(CGFloat, minimumWidth, setMinimumWidth, numberWithDouble, 0)
- (NSInteger)indexOfItemWithSubmenu:(NSMenu *)m { NSArray *a = [self itemArray]; for (NSUInteger i = 0; i < [a count]; i++) if ([[a objectAtIndex:i] submenu] == m) return (NSInteger)i; return -1; } - (void)submenuAction:(id)s {}
@end

@implementation NSButton (NSToolkit)
NUMBER(BOOL, hasDestructiveAction, setHasDestructiveAction, numberWithBool, NO)
@end

@implementation NSMenuItem (NSToolkit)
// The menu bar of the desktop shows texts only. The view is kept for its owner.
- (NSView *)view { return objc_getAssociatedObject(self, @selector(view)); } - (void)setView:(NSView *)v { objc_setAssociatedObject(self, @selector(view), v, OBJC_ASSOCIATION_RETAIN); }
- (BOOL)allowsKeyEquivalentWhenHidden { return [objc_getAssociatedObject(self, @selector(allowsKeyEquivalentWhenHidden)) boolValue]; }
- (void)setAllowsKeyEquivalentWhenHidden:(BOOL)y { objc_setAssociatedObject(self, @selector(allowsKeyEquivalentWhenHidden), @(y), OBJC_ASSOCIATION_RETAIN); }
@end
@implementation NSFontManager (NSToolkit)
- (NSMenu *)fontMenu:(BOOL)create { return objc_getAssociatedObject(self, @selector(fontMenu:)); }
- (void)setFontMenu:(NSMenu *)m { objc_setAssociatedObject(self, @selector(fontMenu:), m, OBJC_ASSOCIATION_RETAIN); }
- (NSString *)localizedNameForFamily:(NSString *)f face:(NSString *)n { return [n length] && ![n isEqual:@"Regular"] ? [NSString stringWithFormat:@"%@ %@", f, n] : f; }
@end

// The panel that shows the fonts does not exist, only its object.
@interface NSFontPanel : NSPanel @property (copy) NSFont *font; @property (getter=isEnabled) BOOL enabled; @end
@implementation NSFontPanel
static NSFontPanel *fonts; + (NSFontPanel *)sharedFontPanel { if (!fonts) fonts = [[self alloc] init]; return fonts; } + (BOOL)sharedFontPanelExists { return fonts != nil; }
- (void)setPanelFont:(NSFont *)f isMultiple:(BOOL)y { self.font = f; } - (NSFont *)panelConvertFont:(NSFont *)f { return self.font ? self.font : f; } - (void)dealloc { [_font release]; [super dealloc]; }
@end

@implementation NSView (NSLayerPolicy)
// Layers are drawn anew whenever their view asks for it (1, on setNeedsDisplay).
NUMBER(NSInteger, layerContentsRedrawPolicy, setLayerContentsRedrawPolicy, numberWithInteger, 1)
NUMBER(NSInteger, layerContentsPlacement, setLayerContentsPlacement, numberWithInteger, 0)
@end
