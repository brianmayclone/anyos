// What older programs still use: messages as functions, tints, drawing in three parts.
#import "view.h"
#define NAME(n, v) NSString *const n = @v;
NAME(NSAccessibilityCloseButtonAttribute, "AXCloseButton") NAME(NSAccessibilityDescriptionAttribute, "AXDescription") NAME(NSAccessibilityFullScreenButtonAttribute, "AXFullScreenButton") NAME(NSAccessibilityMinimizeButtonAttribute, "AXMinimizeButton")
NAME(NSAccessibilityStandardWindowSubrole, "AXStandardWindow") NAME(NSAccessibilitySubroleAttribute, "AXSubrole") NAME(NSAccessibilityTitleAttribute, "AXTitle") NAME(NSAccessibilityZoomButtonAttribute, "AXZoomButton")
NAME(NSCharacterEncodingDocumentOption, "CharacterEncoding") NAME(NSControlTintDidChangeNotification, "NSControlTintDidChangeNotification") NAME(NSImageNameComputer, "NSComputer") NAME(NSImageNameNetwork, "NSNetwork")
NAME(NSWindowWillMiniaturizeNotification, "NSWindowWillMiniaturizeNotification") NAME(NSWorkspaceRecycleOperation, "recycle") NAME(NSWorkspaceWillPowerOffNotification, "NSWorkspaceWillPowerOffNotification")
const CGFloat NSDarkGray = 1 / 3.;

void NSDisableScreenUpdates(void) { } void NSEnableScreenUpdates(void) { } void NSSetFocusRingStyle(NSUInteger p) { }
void NSFrameRectWithWidthUsingOperation(NSRect r, CGFloat w, NSCompositingOperation o) { NSRect e[4] = {{r.origin, {r.size.width, w}}, {{r.origin.x, NSMaxY(r) - w}, {r.size.width, w}}, {{r.origin.x, r.origin.y + w}, {w, r.size.height - 2 * w}}, {{NSMaxX(r) - w, r.origin.y + w}, {w, r.size.height - 2 * w}}}; for (int i = 0; i < 4; i++) NSRectFillUsingOperation(e[i], o); }
// The ends keep their size, the middle fills the rest.
void NSDrawThreePartImage(NSRect r, NSImage *a, NSImage *m, NSImage *b, BOOL upright, NSCompositingOperation o, CGFloat alpha, BOOL flipped) {
  CGFloat all = upright ? r.size.height : r.size.width, one = a ? upright ? a.size.height : a.size.width : 0, two = b ? upright ? b.size.height : b.size.width : 0; if (one + two > all && one + two > 0) { CGFloat k = all / (one + two); one *= k; two *= k; }
  NSRect p[3] = {r, r, r}; if (upright) { BOOL down = flipped; p[0].size.height = one; p[2].size.height = two; p[1].size.height = all - one - two; p[0].origin.y = down ? r.origin.y : NSMaxY(r) - one; p[1].origin.y = r.origin.y + (down ? one : two); p[2].origin.y = down ? NSMaxY(r) - two : r.origin.y; }
  else { p[0].size.width = one; p[2].size.width = two; p[1].size.width = all - one - two; p[1].origin.x += one; p[2].origin.x = NSMaxX(r) - two; }
  NSImage *i[3] = {a, m, b}; for (int n = 0; n < 3; n++) if (p[n].size.width > 0 && p[n].size.height > 0) [i[n] drawInRect:p[n] fromRect:NSZeroRect operation:o fraction:alpha respectFlipped:YES hints:nil];
}

// Answers: 1 first button, 0 second, -1 third.
static NSAlert *alert(NSAlertStyle s, NSString *t, NSString *f, va_list l, NSString *one, NSString *two, NSString *three) {
  NSAlert *a = [[[NSAlert alloc] init] autorelease]; a.alertStyle = s; a.messageText = t ? t : @""; if (f) a.informativeText = [[[NSString alloc] initWithFormat:f arguments:l] autorelease]; [a addButtonWithTitle:one ? one : @"OK"]; if (two) [a addButtonWithTitle:two]; if (three) [a addButtonWithTitle:three]; return a;
}
static NSInteger answer(NSInteger r, BOOL second) { r -= NSAlertFirstButtonReturn; return r == 0 ? 1 : r == 1 ? second ? 0 : -1 : -1; }
#define RUN(n, s) NSInteger n(NSString *t, NSString *f, NSString *one, NSString *two, NSString *three, ...) { va_list l; va_start(l, three); NSAlert *a = alert(s, t, f, l, one, two, three); va_end(l); return answer([a runModal], two != nil); }
RUN(NSRunAlertPanel, NSAlertStyleWarning) RUN(NSRunInformationalAlertPanel, NSAlertStyleInformational) RUN(NSRunCriticalAlertPanel, NSAlertStyleCritical)
static void sheet(NSAlert *a, NSWindow *w, id o, SEL done, SEL gone, void *x, BOOL second) {
  void (^end)(NSModalResponse) = ^(NSModalResponse r) { NSInteger n = answer(r, second); void (*call)(id, SEL, id, NSInteger, void *) = (void (*)(id, SEL, id, NSInteger, void *))objc_msgSend; if (done) call(o, done, w, n, x); if (gone) call(o, gone, w, n, x); };
  if (w) [a beginSheetModalForWindow:w completionHandler:end]; else end([a runModal]);
}
#define SHEET(n, s) void n(NSString *t, NSString *one, NSString *two, NSString *three, NSWindow *w, id o, SEL done, SEL gone, void *x, NSString *f, ...) { va_list l; va_start(l, f); NSAlert *a = alert(s, t, f, l, one, two, three); va_end(l); sheet(a, w, o, done, gone, x, two != nil); }
SHEET(NSBeginAlertSheet, NSAlertStyleWarning) SHEET(NSBeginInformationalAlertSheet, NSAlertStyleInformational) SHEET(NSBeginCriticalAlertSheet, NSAlertStyleCritical)

@implementation NSColor (NSTints)
+ (NSUInteger)currentControlTint { return 1; } + (NSColor *)colorForControlTint:(NSUInteger)t { return [NSColor controlAccentColor]; }
@end
@implementation NSObject (NSOldAccessibility)
- (BOOL)accessibilitySetOverrideValue:(id)v forAttribute:(NSString *)a { return NO; }
@end
@implementation NSCell (NSDirection)
- (NSInteger)userInterfaceLayoutDirection { return 0; } - (void)setUserInterfaceLayoutDirection:(NSInteger)d { }
@end
@implementation NSButtonCell (NSOldButtons)
- (BOOL)showsBorderOnlyWhileMouseInside { return NO; } - (void)setShowsBorderOnlyWhileMouseInside:(BOOL)y { }
@end
@implementation NSApplication (NSPresentation)
- (NSUInteger)currentSystemPresentationOptions { return 0; }
@end
// Nothing speaks here.
@interface NSSpeechSynthesizer : NSObject
@end
@implementation NSSpeechSynthesizer
- (id)initWithVoice:(NSString *)v { [self release]; return nil; } - (id)init { return [self initWithVoice:nil]; } + (NSArray *)availableVoices { return [NSArray array]; } + (NSString *)defaultVoice { return @""; } + (BOOL)isAnyApplicationSpeaking { return NO; }
@end
@implementation NSWindow (NSOldWindows)
- (void)useOptimizedDrawing:(BOOL)y { } - (BOOL)canStoreColor { return YES; } - (void)disableFlushWindow { } - (void)enableFlushWindow { } - (void)flushWindow { } - (void)flushWindowIfNeeded { }
@end
// The corner between the header and the scroller of a table.
@interface _NSCornerView : NSView
@end
@implementation _NSCornerView
@end
// Alerts made in one call answer with 1, 0 and -1.
@interface MXEOldAlert : NSAlert { @public BOOL _second; }
@end
@implementation MXEOldAlert
- (NSModalResponse)runModal { return answer([super runModal], _second); }
- (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^)(NSModalResponse))h { BOOL second = _second; [super beginSheetModalForWindow:w completionHandler:h ? ^(NSModalResponse r) { h(answer(r, second)); } : (void (^)(NSModalResponse))nil]; }
@end
@implementation NSAlert (NSOldAlerts)
+ (NSAlert *)alertWithMessageText:(NSString *)t defaultButton:(NSString *)one alternateButton:(NSString *)two otherButton:(NSString *)three informativeTextWithFormat:(NSString *)f, ... {
  va_list l; va_start(l, f); NSString *more = f ? [[[NSString alloc] initWithFormat:f arguments:l] autorelease] : @""; va_end(l);
  MXEOldAlert *a = [[[MXEOldAlert alloc] init] autorelease]; a.messageText = t ? t : @""; a.informativeText = more; [a addButtonWithTitle:one ? one : @"OK"]; if (two) [a addButtonWithTitle:two]; if (three) [a addButtonWithTitle:three]; a->_second = two != nil; return a;
}
- (void)beginSheetModalForWindow:(NSWindow *)w modalDelegate:(id)o didEndSelector:(SEL)done contextInfo:(void *)x {
  void (*call)(id, SEL, id, NSInteger, void *) = (void (*)(id, SEL, id, NSInteger, void *))objc_msgSend; [self beginSheetModalForWindow:w completionHandler:^(NSModalResponse r) { if (done) call(o, done, self, r, x); }];
}
@end
@implementation NSMenuItem (NSParents)
- (NSMenuItem *)parentItem { NSMenu *m = [self menu], *up = [m supermenu]; for (NSMenuItem *i in [up itemArray]) if ([i submenu] == m) return i; return nil; }
@end
// The colours follow the wish for the whole program; that of one window is only remembered.
static char wish;
@implementation NSWindow (NSAppearances)
- (NSAppearance *)appearance { return objc_getAssociatedObject(self, &wish); } - (void)setAppearance:(NSAppearance *)a { objc_setAssociatedObject(self, &wish, a, OBJC_ASSOCIATION_RETAIN); }
- (void)invalidateShadow { } + (NSInteger)windowNumberAtPoint:(NSPoint)p belowWindowWithWindowNumber:(NSInteger)n { BOOL below = n == 0; for (NSWindow *w in [NSApp orderedWindows]) { if (!below) { below = [w windowNumber] == n; continue; } if ([w isVisible] && NSPointInRect(p, [w frame])) return [w windowNumber]; } return 0; }
@end
@implementation NSMenu (NSBars)
- (CGFloat)menuBarHeight { return self == [NSApp mainMenu] ? 24 : 0; }
@end
@implementation NSView (NSOldDrawing)
- (BOOL)lockFocusIfCanDraw { if (![self window] || [self isHiddenOrHasHiddenAncestor]) return NO; [self lockFocus]; return YES; } - (void)getRectsBeingDrawn:(const NSRect **)r count:(NSInteger *)n { static NSRect all; all = [self visibleRect]; if (r) *r = &all; if (n) *n = 1; }
@end

// Colours of the system panel without their opacity.
@implementation NSColor (NSOldPanel)
static BOOL ignores_alpha = YES;
+ (BOOL)ignoresAlpha { return ignores_alpha; }
+ (void)setIgnoresAlpha:(BOOL)y { ignores_alpha = y; }
@end

// ---- Places and marks that have newer names

static char movable, main_button;
@implementation NSWindow (NSOldPlaces)
- (NSPoint)convertBaseToScreen:(NSPoint)p { return [self convertPointToScreen:p]; }
- (NSPoint)convertScreenToBase:(NSPoint)p { return [self convertPointFromScreen:p]; }
- (BOOL)isMovable { return !objc_getAssociatedObject(self, &movable); }
- (void)setMovable:(BOOL)y { objc_setAssociatedObject(self, &movable, y ? nil : @"no", OBJC_ASSOCIATION_RETAIN); }
// Return presses this button.
- (NSButtonCell *)defaultButtonCell { return objc_getAssociatedObject(self, &main_button); }
- (void)setDefaultButtonCell:(NSButtonCell *)c {
  NSButtonCell *old = [self defaultButtonCell];
  if (c == old) return;
  NSButton *a = (NSButton *)[old controlView], *b = (NSButton *)[c controlView];
  if ([a isKindOfClass:[NSButton class]] && [[a keyEquivalent] isEqual:@"\r"]) [a setKeyEquivalent:@""];
  if ([b isKindOfClass:[NSButton class]]) [b setKeyEquivalent:@"\r"];
  objc_setAssociatedObject(self, &main_button, c, OBJC_ASSOCIATION_RETAIN);
}
@end
@implementation NSMenu (NSOldMenus)
- (NSInteger)indexOfItemWithTarget:(id)t andAction:(SEL)a {
  NSInteger n = 0;
  for (NSMenuItem *i in [self itemArray]) { if ([i target] == t && (!a || [i action] == a)) return n; n++; }
  return -1;
}
@end
@implementation NSPopUpButton (NSOldMenus)
- (NSString *)itemTitleAtIndex:(NSInteger)i { return [[self itemAtIndex:i] title]; }
- (NSInteger)indexOfItemWithTarget:(id)t andAction:(SEL)a { return [[self menu] indexOfItemWithTarget:t andAction:a]; }
@end
@implementation NSImage (NSOldImages)
- (BOOL)scalesWhenResized { return YES; } - (void)setScalesWhenResized:(BOOL)y { }
- (NSImageRep *)bestRepresentationForDevice:(NSDictionary *)d { const NSSize s = [self size]; return [self bestRepresentationForRect:NSMakeRect(0, 0, s.width, s.height) context:nil hints:nil]; }
- (NSUInteger)cacheMode { return 0; } - (void)setCacheMode:(NSUInteger)m { }
@end

// ---- Heads of tables. The desktop draws them.

static char marked;
@implementation NSTableHeaderView (NSOldHeads)
- (NSRect)headerRectOfColumn:(NSInteger)c { NSRect r = [[self tableView] rectOfColumn:c]; r.origin.y = 0; r.size.height = 28; return r; }
- (NSInteger)columnAtPoint:(NSPoint)p { return [[self tableView] columnAtPoint:NSMakePoint(p.x, 0)]; }
@end
@implementation NSTableView (NSOldTables)
- (NSTableColumn *)highlightedTableColumn { return objc_getAssociatedObject(self, &marked); }
- (void)setHighlightedTableColumn:(NSTableColumn *)c { objc_setAssociatedObject(self, &marked, c, OBJC_ASSOCIATION_RETAIN); }
- (BOOL)canDragRowsWithIndexes:(NSIndexSet *)s atPoint:(NSPoint)p { return YES; }
@end
@implementation NSTableHeaderCell (NSSortMarks)
- (NSRect)sortIndicatorRectForBounds:(NSRect)r { return NSMakeRect(NSMaxX(r) - 14, NSMidY(r) - 3, 8, 6); }
- (void)drawSortIndicatorWithFrame:(NSRect)r inView:(NSView *)v ascending:(BOOL)up priority:(NSInteger)n {
  if (n) return;
  const NSRect m = [self sortIndicatorRectForBounds:r];
  const BOOL top = up == [v isFlipped];
  NSBezierPath *p = [NSBezierPath bezierPath];
  [p moveToPoint:NSMakePoint(NSMinX(m), top ? NSMaxY(m) : NSMinY(m))]; [p lineToPoint:NSMakePoint(NSMidX(m), top ? NSMinY(m) : NSMaxY(m))]; [p lineToPoint:NSMakePoint(NSMaxX(m), top ? NSMaxY(m) : NSMinY(m))];
  [[NSColor secondaryLabelColor] setStroke]; [p stroke];
}
@end
@implementation NSTableView (NSOldDrawing)
// The desktop draws both.
- (void)highlightSelectionInClipRect:(NSRect)r { }
- (void)drawBackgroundInClipRect:(NSRect)r { }
@end

// ---- Small questions to views, cells and the workspace

@implementation NSView (NSOldQuestions)
- (BOOL)mouseDownCanMoveWindow { return ![self isOpaque]; }
- (BOOL)shouldDelayWindowOrderingForEvent:(NSEvent *)e { return NO; }
- (BOOL)needsPanelToBecomeKey { return [self acceptsFirstResponder]; }
- (void)scrollClipView:(NSClipView *)c toPoint:(NSPoint)p { [c scrollToPoint:p]; }
- (CGFloat)boundsRotation { return 0; }
// Views stand upright here.
- (void)setBoundsRotation:(CGFloat)a { }
@end
@implementation NSBox (NSContentFrames)
- (void)setFrameFromContentFrame:(NSRect)r {
  const NSRect f = [self frame], c = [[self contentView] frame];
  [self setFrame:NSMakeRect(r.origin.x - c.origin.x, r.origin.y - c.origin.y, r.size.width + f.size.width - c.size.width, r.size.height + f.size.height - c.size.height)];
}
@end
@implementation NSCell (NSExpansion)
- (NSRect)expansionFrameWithFrame:(NSRect)r inView:(NSView *)v { return NSZeroRect; }
- (void)drawWithExpansionFrame:(NSRect)r inView:(NSView *)v { [self drawInteriorWithFrame:r inView:v]; }
@end
@implementation NSImageRep (NSOneFile)
+ (id)imageRepWithContentsOfFile:(NSString *)p { return [[self imageRepsWithContentsOfFile:p] firstObject]; }
+ (id)imageRepWithContentsOfURL:(NSURL *)u { return [u isFileURL] ? [self imageRepWithContentsOfFile:[u path]] : nil; }
@end
@interface NSObject (MXETypesByName)
+ (id)typeWithIdentifier:(NSString *)s;
- (BOOL)conformsToType:(id)t;
@end
@implementation NSWorkspace (NSOldTypes)
- (BOOL)type:(NSString *)a conformsToType:(NSString *)b { 
  if ([a isEqual:b]) return a != nil;
  Class types = NSClassFromString(@"UTType");
  id one = a ? [types typeWithIdentifier:a] : nil, two = b ? [types typeWithIdentifier:b] : nil;
  return one && two && [one conformsToType:two];
}
- (BOOL)openURLs:(NSArray *)a withAppBundleIdentifier:(NSString *)i options:(NSUInteger)o additionalEventParamDescriptor:(id)d launchIdentifiers:(NSArray **)l {
  if (l) *l = nil;
  BOOL good = [a count] > 0;
  for (NSURL *u in a) good &= [self openURL:u];
  return good;
}
@end
@implementation NSBitmapImageRep (NSPlanes)
- (BOOL)isPlanar { return NO; }
@end
@implementation NSBundle (NSOldNibs)
// The table names the owner.
- (BOOL)loadNibFile:(NSString *)n externalNameTable:(NSDictionary *)t withZone:(NSZone *)z { return [self loadNibNamed:[n stringByDeletingPathExtension] owner:[t objectForKey:@"NSOwner"] topLevelObjects:NULL]; }
+ (BOOL)loadNibFile:(NSString *)n externalNameTable:(NSDictionary *)t withZone:(NSZone *)z { return [[NSBundle mainBundle] loadNibFile:n externalNameTable:t withZone:z]; }
@end
