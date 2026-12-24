// Methods that toolkits with their own widgets call on AppKit. Input comes
// from a mouse and a keyboard only, so pens and gestures are at rest.
#import "view.h"
#import <objc/runtime.h>
#define NUMBER(type, get, set, make, first) - (type)get { NSNumber *n = objc_getAssociatedObject(self, @selector(get)); return n ? (type)[n doubleValue] : first; } - (void)set:(type)v { objc_setAssociatedObject(self, @selector(get), [NSNumber make:v], OBJC_ASSOCIATION_RETAIN); }

@implementation NSColor (NSToolkit)
- (NSColor *)colorUsingType:(NSInteger)t { return t == [self type] ? self : t ? nil : [self colorUsingColorSpace:[NSColorSpace sRGBColorSpace]]; }
+ (NSColor *)colorWithDeviceCyan:(CGFloat)c magenta:(CGFloat)m yellow:(CGFloat)y black:(CGFloat)k alpha:(CGFloat)a { return [self colorWithSRGBRed:(1 - c) * (1 - k) green:(1 - m) * (1 - k) blue:(1 - y) * (1 - k) alpha:a]; }
- (void)getCyan:(CGFloat *)c magenta:(CGFloat *)m yellow:(CGFloat *)y black:(CGFloat *)k alpha:(CGFloat *)a { NSColor *s = [self colorUsingColorSpace:[NSColorSpace sRGBColorSpace]]; CGFloat r = [s redComponent], g = [s greenComponent], b = [s blueComponent], d = 1 - fmax(r, fmax(g, b)), l = d < 1 ? 1 - d : 1; if (c) *c = (1 - r - d) / l; if (m) *m = (1 - g - d) / l; if (y) *y = (1 - b - d) / l; if (k) *k = d; if (a) *a = [s alphaComponent]; }
- (void)getWhite:(CGFloat *)w alpha:(CGFloat *)a { NSColor *s = [self colorUsingColorSpace:[NSColorSpace genericGrayColorSpace]]; if (w) *w = [s whiteComponent]; if (a) *a = [s alphaComponent]; }
+ (NSArray *)alternatingContentBackgroundColors { return [NSArray arrayWithObjects:[self controlBackgroundColor], [[self labelColor] colorWithAlphaComponent:.05], nil]; } + (NSArray *)controlAlternatingRowBackgroundColors { return [self alternatingContentBackgroundColors]; }
- (NSColor *)highlightWithLevel:(CGFloat)k { return [self blendedColorWithFraction:k ofColor:[NSColor whiteColor]]; } - (NSColor *)shadowWithLevel:(CGFloat)k { return [self blendedColorWithFraction:k ofColor:[NSColor blackColor]]; }
@end

@implementation NSColorSpace (NSToolkit)
// Colours are not matched to a device: every profile is taken for sRGB.
- (id)initWithICCProfileData:(NSData *)d { CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); self = [self initWithCGColorSpace:s]; CGColorSpaceRelease(s); return self; } - (NSData *)ICCProfileData { return nil; }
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
// The desktop sends the character with the key, so only its case can be changed afterwards.
- (NSString *)charactersByApplyingModifiers:(NSEventModifierFlags)f { NSString *t = [self charactersIgnoringModifiers]; return f & (NSEventModifierFlagShift | NSEventModifierFlagCapsLock) ? [t uppercaseString] : [t lowercaseString]; }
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
NUMBER(NSUInteger, focusRingType, setFocusRingType, numberWithUnsignedInteger, 0) NUMBER(NSUInteger, allowedTouchTypes, setAllowedTouchTypes, numberWithUnsignedInteger, 0) NUMBER(BOOL, wantsBestResolutionOpenGLSurface, setWantsBestResolutionOpenGLSurface, numberWithBool, YES) NUMBER(BOOL, acceptsTouchEvents, setAcceptsTouchEvents, numberWithBool, NO) NUMBER(BOOL, wantsRestingTouches, setWantsRestingTouches, numberWithBool, NO)
- (NSSize)convertSizeToBacking:(NSSize)s { return [self convertRectToBacking:NSMakeRect(0, 0, s.width, s.height)].size; } - (NSSize)convertSizeFromBacking:(NSSize)s { NSSize k = [self convertSizeToBacking:NSMakeSize(1, 1)]; return NSMakeSize(s.width / k.width, s.height / k.height); } - (NSPoint)convertPointToBacking:(NSPoint)p { return [self convertRectToBacking:NSMakeRect(p.x, p.y, 0, 0)].origin; } - (NSPoint)convertPointFromBacking:(NSPoint)p { NSSize k = [self convertSizeToBacking:NSMakeSize(1, 1)]; return NSMakePoint(p.x / k.width, p.y / k.height); }
- (NSView *)nextValidKeyView { NSView *v = [self nextKeyView]; for (int i = 0; v && v != self && i < 1000 && ![v acceptsFirstResponder]; i++) v = [v nextKeyView]; return v == self ? nil : v; } - (NSView *)previousValidKeyView { return nil; }
@end

@implementation NSWindow (NSToolkit)
NUMBER(NSInteger, tabbingMode, setTabbingMode, numberWithInteger, 0) NUMBER(NSInteger, windowTitlebarLayoutDirection, setWindowTitlebarLayoutDirection, numberWithInteger, 0)
NUMBER(NSUInteger, sharingType, setSharingType, numberWithUnsignedInteger, 1) - (void)setColorSpace:(NSColorSpace *)s {}
- (void)performWindowDragWithEvent:(NSEvent *)e {} - (CGFloat)contentBorderThicknessForEdge:(NSRectEdge)e { return 0; } - (void)setContentBorderThickness:(CGFloat)t forEdge:(NSRectEdge)e {} - (void)invalidateCursorRectsForView:(NSView *)v {} - (void)setTitleWithRepresentedFilename:(NSString *)f { [self setRepresentedFilename:f]; [self setTitle:[f lastPathComponent]]; }
+ (NSButton *)standardWindowButton:(NSUInteger)b forStyleMask:(NSWindowStyleMask)m { return nil; }
NUMBER(BOOL, preventsApplicationTerminationWhenModal, setPreventsApplicationTerminationWhenModal, numberWithBool, YES) NUMBER(BOOL, showsToolbarButton, setShowsToolbarButton, numberWithBool, YES)
- (NSString *)tabbingIdentifier { return objc_getAssociatedObject(self, @selector(tabbingIdentifier)); } - (void)setTabbingIdentifier:(NSString *)i { objc_setAssociatedObject(self, @selector(tabbingIdentifier), i, OBJC_ASSOCIATION_COPY); }
- (NSImage *)miniwindowImage { return objc_getAssociatedObject(self, @selector(miniwindowImage)); } - (void)setMiniwindowImage:(NSImage *)i { objc_setAssociatedObject(self, @selector(miniwindowImage), i, OBJC_ASSOCIATION_RETAIN); }
+ (CGFloat)minFrameWidthWithTitle:(NSString *)t styleMask:(NSWindowStyleMask)m { return ceil([t sizeWithAttributes:[NSDictionary dictionaryWithObject:[NSFont boldSystemFontOfSize:13] forKey:NSFontAttributeName]].width) + (m & NSWindowStyleMaskTitled ? 120 : 0); }
@end

@implementation NSApplication (NSToolkit)
- (BOOL)validateMenuItem:(NSMenuItem *)i { return YES; } - (NSMenu *)menu { return [self mainMenu]; } - (void)setMenu:(NSMenu *)m { [self setMainMenu:m]; }
- (BOOL)isFullKeyboardAccessEnabled { return YES; }
- (void)enumerateWindowsWithOptions:(NSInteger)o usingBlock:(void (^)(NSWindow *, BOOL *))b { BOOL stop = NO; for (NSWindow *w in [self orderedWindows]) { b(w, &stop); if (stop) return; } }
@end

@implementation NSMenu (NSToolkit)
NUMBER(CGFloat, minimumWidth, setMinimumWidth, numberWithDouble, 0)
- (NSInteger)indexOfItemWithSubmenu:(NSMenu *)m { NSArray *a = [self itemArray]; for (NSUInteger i = 0; i < [a count]; i++) if ([[a objectAtIndex:i] submenu] == m) return (NSInteger)i; return -1; } - (void)submenuAction:(id)s {}
@end

@implementation NSButton (NSToolkit)
NUMBER(BOOL, hasDestructiveAction, setHasDestructiveAction, numberWithBool, NO)
@end

@implementation NSMenuItem (NSToolkit)
// The menu bar of the desktop shows texts only. The view is kept for its owner.
- (NSView *)view { return objc_getAssociatedObject(self, @selector(view)); } - (void)setView:(NSView *)v { objc_setAssociatedObject(self, @selector(view), v, OBJC_ASSOCIATION_RETAIN); }
@end
@implementation NSFontManager (NSToolkit)
- (NSString *)localizedNameForFamily:(NSString *)f face:(NSString *)n { return [n length] && ![n isEqual:@"Regular"] ? [NSString stringWithFormat:@"%@ %@", f, n] : f; }
@end

// The panel that shows the fonts does not exist, only its object.
@interface NSFontPanel : NSPanel @property (copy) NSFont *font; @property (getter=isEnabled) BOOL enabled; @end
@implementation NSFontPanel
static NSFontPanel *fonts; + (NSFontPanel *)sharedFontPanel { if (!fonts) fonts = [[self alloc] init]; return fonts; } + (BOOL)sharedFontPanelExists { return fonts != nil; }
- (void)setPanelFont:(NSFont *)f isMultiple:(BOOL)y { self.font = f; } - (NSFont *)panelConvertFont:(NSFont *)f { return self.font ? self.font : f; } - (void)dealloc { [_font release]; [super dealloc]; }
@end

// Views side by side, or one above the other, with a line between them that can be moved.
@interface NSSplitView : NSView { NSInteger _held; } @property (assign) id delegate; @property (getter=isVertical) BOOL vertical; @property (nonatomic) NSInteger dividerStyle; @property (copy) NSString *autosaveName; @property (nonatomic, retain) NSColor *dividerColor; @end
@interface NSObject (NSSplitViewDelegate)
- (CGFloat)splitView:(NSSplitView *)s constrainMinCoordinate:(CGFloat)c ofSubviewAt:(NSInteger)i; - (CGFloat)splitView:(NSSplitView *)s constrainMaxCoordinate:(CGFloat)c ofSubviewAt:(NSInteger)i; - (void)splitView:(NSSplitView *)s resizeSubviewsWithOldSize:(NSSize)o; - (void)splitViewDidResizeSubviews:(NSNotification *)n;
@end
NSString *const NSSplitViewDidResizeSubviewsNotification = @"NSSplitViewDidResizeSubviewsNotification", *const NSSplitViewWillResizeSubviewsNotification = @"NSSplitViewWillResizeSubviewsNotification";
@implementation NSSplitView
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _held = -1; _vertical = [c decodeBoolForKey:@"NSIsVertical"]; if ([c containsValueForKey:@"NSDividerStyle"]) _dividerStyle = [c decodeIntegerForKey:@"NSDividerStyle"]; _autosaveName = [[c decodeObjectForKey:@"NSAutosaveName"] copy]; } return self; }
- (void)dealloc { [_autosaveName release]; [_dividerColor release]; [super dealloc]; } - (BOOL)isFlipped { return YES; } - (CGFloat)dividerThickness { return _dividerStyle == 2 ? 1 : 6; } - (NSArray *)arrangedSubviews { return [self subviews]; } - (void)addArrangedSubview:(NSView *)v { [self addSubview:v]; [self adjustSubviews]; } - (BOOL)isSubviewCollapsed:(NSView *)v { return [v isHidden]; }
- (CGFloat)_length:(NSView *)v { NSSize s = v.frame.size; return _vertical ? s.width : s.height; }
- (void)_put:(const CGFloat *)size { CGFloat at = 0; NSSize all = self.bounds.size; NSArray *a = [self subviews]; for (NSUInteger i = 0; i < [a count]; i++) { NSView *v = [a objectAtIndex:i]; [v setFrame:_vertical ? NSMakeRect(at, 0, size[i], all.height) : NSMakeRect(0, at, all.width, size[i])]; at += size[i] + [self dividerThickness]; } [self setNeedsDisplay:YES]; NSNotification *n = [NSNotification notificationWithName:NSSplitViewDidResizeSubviewsNotification object:self]; [[NSNotificationCenter defaultCenter] postNotification:n]; if ([_delegate respondsToSelector:@selector(splitViewDidResizeSubviews:)]) [_delegate splitViewDidResizeSubviews:n]; }
- (void)adjustSubviews { NSArray *a = [self subviews]; NSUInteger n = [a count]; if (!n) return; CGFloat size[n], sum = 0, room = (_vertical ? self.bounds.size.width : self.bounds.size.height) - [self dividerThickness] * (n - 1); for (NSUInteger i = 0; i < n; i++) sum += size[i] = [self _length:[a objectAtIndex:i]]; for (NSUInteger i = 0; i < n; i++) size[i] = fmax(0, sum > 0 ? size[i] * room / sum : room / n); [self _put:size]; }
- (void)resizeSubviewsWithOldSize:(NSSize)o { if ([_delegate respondsToSelector:@selector(splitView:resizeSubviewsWithOldSize:)]) [_delegate splitView:self resizeSubviewsWithOldSize:o]; else [self adjustSubviews]; }
- (void)setPosition:(CGFloat)p ofDividerAtIndex:(NSInteger)i { NSArray *a = [self subviews]; NSUInteger n = [a count]; if (i < 0 || (NSUInteger)i + 1 >= n) return; CGFloat size[n], start = 0; for (NSUInteger k = 0; k < n; k++) { size[k] = [self _length:[a objectAtIndex:k]]; if (k < (NSUInteger)i) start += size[k] + [self dividerThickness]; } CGFloat both = size[i] + size[i + 1], low = start, high = start + both; if ([_delegate respondsToSelector:@selector(splitView:constrainMinCoordinate:ofSubviewAt:)]) low = [_delegate splitView:self constrainMinCoordinate:low ofSubviewAt:i]; if ([_delegate respondsToSelector:@selector(splitView:constrainMaxCoordinate:ofSubviewAt:)]) high = [_delegate splitView:self constrainMaxCoordinate:high ofSubviewAt:i]; p = fmin(fmax(p, low), high); size[i] = fmin(fmax(0, p - start), both); size[i + 1] = both - size[i]; [self _put:size]; }
- (NSInteger)_lineAt:(NSPoint)p { CGFloat x = _vertical ? p.x : p.y, at = 0; NSArray *a = [self subviews]; for (NSUInteger i = 0; i + 1 < [a count]; i++) { at += [self _length:[a objectAtIndex:i]]; if (x >= at - 2 && x <= at + [self dividerThickness] + 2) return (NSInteger)i; at += [self dividerThickness]; } return -1; }
- (NSView *)hitTest:(NSPoint)p { NSView *v = [super hitTest:p]; return v && [self _lineAt:[self convertPoint:p fromView:[self superview]]] >= 0 ? self : v; }
- (void)mouseDown:(NSEvent *)e { _held = [self _lineAt:[self convertPoint:[e locationInWindow] fromView:nil]]; } - (void)mouseDragged:(NSEvent *)e { NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; if (_held >= 0) [self setPosition:_vertical ? p.x : p.y ofDividerAtIndex:_held]; }
- (void)drawRect:(NSRect)r { NSArray *a = [self subviews]; for (NSUInteger i = 0; i + 1 < [a count]; i++) { NSRect f = [[a objectAtIndex:i] frame]; [self drawDividerInRect:_vertical ? NSMakeRect(NSMaxX(f), 0, [self dividerThickness], self.bounds.size.height) : NSMakeRect(0, NSMaxY(f), self.bounds.size.width, [self dividerThickness])]; } }
- (void)drawDividerInRect:(NSRect)r { [_dividerColor ? _dividerColor : [NSColor separatorColor] set]; NSRectFill(_vertical ? NSMakeRect(NSMidX(r) - .5, r.origin.y, 1, r.size.height) : NSMakeRect(r.origin.x, NSMidY(r) - .5, r.size.width, 1)); }
@end

// A text field with a list of proposals. The list cannot be opened yet.
@interface NSComboBox : NSTextField { NSMutableArray *_list; } @property NSInteger numberOfVisibleItems; @property BOOL completes, usesDataSource; @property (assign) id dataSource; @end
@implementation NSComboBox
- (NSMutableArray *)_all { if (!_list) _list = [[NSMutableArray alloc] init]; return _list; } - (void)dealloc { [_list release]; [super dealloc]; } - (void)addItemWithObjectValue:(id)o { [[self _all] addObject:o]; } - (void)addItemsWithObjectValues:(NSArray *)a { [[self _all] addObjectsFromArray:a]; } - (void)removeAllItems { [[self _all] removeAllObjects]; } - (NSInteger)numberOfItems { return (NSInteger)[[self _all] count]; } - (NSArray *)objectValues { return [NSArray arrayWithArray:[self _all]]; } - (id)itemObjectValueAtIndex:(NSInteger)i { return [[self _all] objectAtIndex:(NSUInteger)i]; }
- (void)selectItemAtIndex:(NSInteger)i { [self setObjectValue:[self itemObjectValueAtIndex:i]]; } - (void)selectItemWithObjectValue:(id)o { NSUInteger i = [[self _all] indexOfObject:o]; if (i != NSNotFound) [self selectItemAtIndex:(NSInteger)i]; } - (NSInteger)indexOfSelectedItem { NSUInteger i = [[self _all] indexOfObject:[self stringValue]]; return i == NSNotFound ? -1 : (NSInteger)i; } - (void)reloadData {}
@end
