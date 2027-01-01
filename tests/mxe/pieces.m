// Small parts that toolkits ask for: web views that report a failure, attachments, themed bars, text for numbers.
#import <MediaAccessibility/MediaAccessibility.h>
#import <AppKit/AppKit.h>
#include <objc/runtime.h>
#include <string.h>
#include <strings.h>
#include <xlocale.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
@interface WKUserContentController : NSObject - (void)addUserScript:(id)s; - (NSArray *)userScripts; @end
@interface WKUserScript : NSObject - (id)initWithSource:(NSString *)s injectionTime:(NSInteger)t forMainFrameOnly:(BOOL)y; - (NSString *)source; @end
@interface WebView : NSView
@property (nonatomic, weak) id frameLoadDelegate;
+ (void)registerURLSchemeAsLocal:(NSString *)s;
- (id)mainFrame; - (NSString *)mainFrameURL; - (void)close;
@end
@interface Listener : NSObject { @public int started, failed; id frame; NSError *error; } @end
@implementation Listener
- (void)webView:(id)v didStartProvisionalLoadForFrame:(id)f { started++; frame = f; }
- (void)webView:(id)v didFailProvisionalLoadWithError:(NSError *)e forFrame:(id)f { failed += f == frame; error = e; }
@end
@interface WKWebViewConfiguration : NSObject - (WKUserContentController *)userContentController; @end
@interface WKWebView : NSView - (id)initWithFrame:(NSRect)r configuration:(WKWebViewConfiguration *)c; - (void)setNavigationDelegate:(id)d; - (id)loadRequest:(NSURLRequest *)r; - (NSURL *)URL; - (void)evaluateJavaScript:(NSString *)s completionHandler:(void (^)(id, NSError *))f; - (WKWebViewConfiguration *)configuration; @end
@interface NSSpellChecker : NSObject
+ (NSSpellChecker *)sharedSpellChecker; - (NSPanel *)spellingPanel;
- (NSInteger)requestCheckingOfString:(NSString *)s range:(NSRange)r types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)g completionHandler:(void (^)(NSInteger, NSArray *, id, NSInteger))done;
- (NSInteger)requestCandidatesForSelectedRange:(NSRange)r inString:(NSString *)s types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)g completionHandler:(void (^)(NSInteger, NSArray *))done;
- (NSArray *)checkString:(NSString *)s range:(NSRange)r types:(uint64_t)t options:(NSDictionary *)o inSpellDocumentWithTag:(NSInteger)g orthography:(id *)w wordCount:(NSInteger *)n;
@end
@interface NSTextAttachment : NSObject - (void)setImage:(NSImage *)i; - (id)attachmentCell; @end
@interface NSURLCredential : NSObject + (NSURLCredential *)credentialWithUser:(NSString *)u password:(NSString *)p persistence:(NSUInteger)k; - (NSString *)user; - (NSString *)password; - (BOOL)hasPassword; @end
@interface NSAttributedString (Attachment) + (NSAttributedString *)attributedStringWithAttachment:(NSTextAttachment *)a; @end
typedef struct { UInt32 version; UInt16 kind; CGRect bounds; SInt32 least, most, value; UInt32 reserved; UInt16 attributes; UInt8 enabled, filler; } Track;
extern OSStatus GetThemeMenuItemExtra(UInt16, SInt16 *, SInt16 *), GetThemeMenuSeparatorHeight(SInt16 *);
extern CTFontUIFontType HIThemeGetUIFontType(UInt16);
extern OSStatus HIThemeDrawTrack(const Track *, const CGRect *, CGContextRef, UInt32), HIThemeBrushCreateCGColor(SInt16, CGColorRef *);
extern const int _c_locale;
extern const char *GetMacOSStatusErrorString(OSStatus);
extern int sprintf_l(char *, locale_t, const char *, ...), vsprintf_l(char *, locale_t, const char *, va_list);
typedef struct { unsigned blocks; size_t in_use, most, allocated; } Statistics; extern void malloc_zone_statistics(void *, Statistics *);

static int listed(char *out, const char *f, ...) { va_list a; va_start(a, f); int n = vsprintf_l(out, NULL, f, a); va_end(a); return n; }
@interface Watcher : NSObject { @public int started; NSError *error; id begun; BOOL same; } @end
@implementation Watcher
- (void)webView:(id)v didStartProvisionalNavigation:(id)n { started++; begun = n; }
- (void)webView:(id)v didFailProvisionalNavigation:(id)n withError:(NSError *)e { same = begun == n; error = e; }
@end
@interface NSString (Patterns) - (BOOL)isLike:(NSString *)p; - (BOOL)isCaseInsensitiveLike:(NSString *)p; @end
@interface OwnCell : NSTextFieldCell @end
@implementation OwnCell @end
@interface OwnSearch : NSSearchField @end
@implementation OwnSearch @end
@interface CellTarget : NSObject { @public int hits; } @end
@implementation CellTarget
- (void)hit:(id)s { hits++; }
@end
@protocol Follows - (BOOL)trackMouse:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v untilMouseUp:(BOOL)y; @end
@interface OwnWindow : NSWindow @end
@implementation OwnWindow @end

static NSWindow *testWindow(Class cls, CGFloat x) {
    NSWindow *w = [[cls alloc] initWithContentRect:NSMakeRect(x, 100, 160, 90) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
    w.releasedWhenClosed = NO;
    return w;
}

@interface NSView (DrawingProbe)
- (void)displayRectIgnoringOpacity:(NSRect)r inContext:(NSGraphicsContext *)g;
@end
@interface FocusProbe : NSView { @public NSView *peer; BOOL entered, nested, restored; } @end
@implementation FocusProbe
- (BOOL)acceptsFirstResponder { return YES; }
- (void)drawRect:(NSRect)r {
    entered = [NSView focusView] == self;
    [peer lockFocus];
    nested = [NSView focusView] == peer && self.window.firstResponder == self;
    [peer unlockFocus];
    restored = [NSView focusView] == self;
}
@end

static void checkDrawingFocus(CGContextRef bitmap) {
    NSWindow *w = testWindow([NSWindow class], 100);
    FocusProbe *probe = [[FocusProbe alloc] initWithFrame:NSMakeRect(0, 0, 100, 4)];
    NSView *peer = [[NSView alloc] initWithFrame:NSMakeRect(0, 8, 100, 4)];
    probe->peer = peer;
    [w.contentView addSubview:probe]; [w.contentView addSubview:peer];
    CHECK([w makeFirstResponder:probe] && w.firstResponder == probe && ![NSView focusView]);
    NSGraphicsContext *before = NSGraphicsContext.currentContext;
    [w.contentView lockFocus];
    CHECK([NSView focusView] == w.contentView && w.firstResponder == probe);
    peer.hidden = YES;
    BOOL locked = [peer lockFocusIfCanDraw];
    CHECK(!locked && [NSView focusView] == w.contentView);
    if (locked) [peer unlockFocus];
    peer.hidden = NO;
    locked = [peer lockFocusIfCanDraw];
    CHECK(locked && [NSView focusView] == peer && w.firstResponder == probe);
    if (locked) [peer unlockFocus];
    CHECK([NSView focusView] == w.contentView);
    NSGraphicsContext *outer = NSGraphicsContext.currentContext;
    [probe displayRectIgnoringOpacity:probe.bounds inContext:[NSGraphicsContext graphicsContextWithCGContext:bitmap flipped:NO]];
    CHECK(probe->entered && probe->nested && probe->restored);
    CHECK([NSView focusView] == w.contentView && NSGraphicsContext.currentContext == outer);
    [w.contentView unlockFocus];
    CHECK(![NSView focusView] && NSGraphicsContext.currentContext == before && w.firstResponder == probe);
    [w close];
}

static void checkFullScreenSizes(void) {
    NSWindow *a = testWindow([NSWindow class], 100), *b = testWindow([OwnWindow class], 300);
    NSSize small = NSMakeSize(80, 40), large = NSMakeSize(800, 600);
    NSSize low = NSMakeSize(91.25, 55.5), high = NSMakeSize(1200.5, 720.75);
    a.contentMinSize = small;
    b.contentMaxSize = large;
    CHECK(NSEqualSizes(a.minFullScreenContentSize, small) && NSEqualSizes(a.maxFullScreenContentSize, a.contentMaxSize));
    CHECK(NSEqualSizes(b.minFullScreenContentSize, b.contentMinSize) && NSEqualSizes(b.maxFullScreenContentSize, large));
    a.minFullScreenContentSize = low;
    b.maxFullScreenContentSize = high;
    a.contentMaxSize = large;
    b.contentMinSize = small;
    CHECK(NSEqualSizes(a.minFullScreenContentSize, low) && NSEqualSizes(a.maxFullScreenContentSize, large));
    CHECK(NSEqualSizes(b.minFullScreenContentSize, small) && NSEqualSizes(b.maxFullScreenContentSize, high));
    CHECK(NSEqualSizes(a.contentMinSize, small) && NSEqualSizes(b.contentMaxSize, large));
    b.minFullScreenContentSize = low;
    a.maxFullScreenContentSize = high;
    CHECK(NSEqualSizes(b.minFullScreenContentSize, low) && NSEqualSizes(a.maxFullScreenContentSize, high));
    a.minFullScreenContentSize = NSZeroSize;
    a.maxFullScreenContentSize = NSZeroSize;
    CHECK(NSEqualSizes(b.minFullScreenContentSize, low) && NSEqualSizes(b.maxFullScreenContentSize, high));
    b.minFullScreenContentSize = NSZeroSize;
    b.contentMinSize = low;
    b.contentMaxSize = NSMakeSize(900, 650);
    CHECK(NSEqualSizes(a.minFullScreenContentSize, NSZeroSize) && NSEqualSizes(a.maxFullScreenContentSize, NSZeroSize));
    CHECK(NSEqualSizes(b.minFullScreenContentSize, NSZeroSize) && NSEqualSizes(b.maxFullScreenContentSize, high));
    CHECK(NSEqualSizes(a.contentMinSize, small) && NSEqualSizes(a.contentMaxSize, large));
    [a close]; [b close];
}

@interface NSApplication (WindowProbe)
- (void)_setKeyWindow:(NSWindow *)window;
- (void)_setMainWindow:(NSWindow *)window;
@end
static void checkKeyWindow(void) {
    NSWindow *a = testWindow([NSWindow class], 100), *b = testWindow([OwnWindow class], 300);
    [a orderFront:nil]; [b orderFront:nil];
    [NSApp _setKeyWindow:a];
    CHECK(NSApp.keyWindow == a && a.keyWindow && !b.keyWindow);
    [NSApp _setKeyWindow:a];
    CHECK(NSApp.keyWindow == a && a.keyWindow && !b.keyWindow);
    [NSApp _setKeyWindow:b];
    CHECK(NSApp.keyWindow == b && !a.keyWindow && b.keyWindow);
    [NSApp _setKeyWindow:nil];
    CHECK(!NSApp.keyWindow && !a.keyWindow && !b.keyWindow);
    [NSApp _setKeyWindow:nil];
    CHECK(!NSApp.keyWindow && !a.keyWindow && !b.keyWindow);
    [a close]; [b close];
}

@interface OwnMenu : NSMenu
@property NSInteger marker;
@end
@implementation OwnMenu
- (instancetype)initWithTitle:(NSString *)title {
    if ([title isEqual:@"Disabled"]) return nil;
    if ((self = [super initWithTitle:title]))
        [self addItemWithTitle:@"Initial" action:NULL keyEquivalent:@""];
    return self;
}
- (id)copyWithZone:(NSZone *)zone {
    OwnMenu *copy = [super copyWithZone:zone];
    if ([copy isKindOfClass:[OwnMenu class]]) copy.marker = self.marker;
    return copy;
}
@end
@interface OwnItem : NSMenuItem @end
static __weak id initialObject;
@implementation OwnItem
- (instancetype)initWithTitle:(NSString *)title action:(SEL)action keyEquivalent:(NSString *)key {
    if ([title isEqual:@"Disabled"]) return nil;
    if ((self = [super initWithTitle:title action:action keyEquivalent:key])) {
        self.representedObject = [NSObject new];
        initialObject = self.representedObject;
    }
    return self;
}
@end

@interface NSPopUpButtonCell (OriginTest)
- (NSPoint)_popupOriginForFrame:(NSRect)frame inView:(NSView *)view;
@end
@interface FlippedPopupView : NSView @end
@implementation FlippedPopupView
- (BOOL)isFlipped { return YES; }
@end
static void checkMenuCopy(void) {
    OwnMenu *root = [[OwnMenu alloc] initWithTitle:@"Root"];
    OwnMenu *child = [[OwnMenu alloc] initWithTitle:@"Child"];
    [root removeAllItems];
    root.marker = 12;
    child.marker = 34;
    OwnItem *item = [[OwnItem alloc] initWithTitle:@"Entry" action:NULL keyEquivalent:@""];
    item.submenu = child;
    [root addItem:item];
    NSPopUpButtonCell *popup = [[NSPopUpButtonCell alloc] initTextCell:@"" pullsDown:NO];
    NSRect frame = NSMakeRect(200, 30, 40, 20);
    NSView *plain = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 400, 100)];
    NSView *flipped = [[FlippedPopupView alloc] initWithFrame:plain.frame];
    [popup addItemWithTitle:@"Book"];
    CHECK(popup.preferredEdge == NSMinYEdge && [popup _popupOriginForFrame:frame inView:plain].y == 30);
    CHECK([popup _popupOriginForFrame:frame inView:flipped].y == 50);
    popup.preferredEdge = NSMaxYEdge;
    CHECK([popup _popupOriginForFrame:frame inView:flipped].y == 70 + popup.menu.size.height);
    NSPopUpButtonCell *other = [popup copy];
    popup.preferredEdge = NSMinXEdge;
    CHECK(other.preferredEdge == NSMaxYEdge && [popup _popupOriginForFrame:frame inView:plain].x == 200 - popup.menu.size.width);
    popup.preferredEdge = NSMaxXEdge;
    CHECK([popup _popupOriginForFrame:frame inView:plain].x == 240);
    CHECK(popup.autoenablesItems);
    popup.autoenablesItems = NO;
    CHECK(!popup.menu.autoenablesItems && !popup.autoenablesItems);
    popup.menu = root;
    CHECK(popup.autoenablesItems);
    NSPopUpButton *button = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    NSPopUpButtonCell *cell = (NSPopUpButtonCell *)button.cell;
    cell.autoenablesItems = NO;
    CHECK(button.menu && !button.menu.autoenablesItems && popup.autoenablesItems);
    button.menu.autoenablesItems = YES;
    CHECK(cell.autoenablesItems);
    NSAppearance *app = NSApp.appearance, *drawing = NSAppearance.currentDrawingAppearance;
    NSAppearance *dark = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    NSAppearance *light = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    CHECK(!root.appearance && [root.effectiveAppearance.name isEqual:drawing.name]);
    root.appearance = dark;
    CHECK(dark && root.appearance == dark && root.effectiveAppearance == dark);
    CHECK(!child.appearance && [child.effectiveAppearance.name isEqual:drawing.name]);
    child.appearance = light;
    CHECK(light && child.effectiveAppearance == light && root.effectiveAppearance == dark);
    OwnMenu *copy;
    @autoreleasepool { copy = [root copy]; }
    NSMenuItem *entry = [copy itemAtIndex:0];
    CHECK(copy != root && [copy isKindOfClass:[OwnMenu class]] && copy.marker == 12);
    CHECK(entry != item && [entry isKindOfClass:[OwnItem class]]);
    CHECK(entry.menu == copy && item.menu == root);
    CHECK(!initialObject && entry.representedObject == item.representedObject);
    CHECK(entry.submenu != child && [entry.submenu isKindOfClass:[OwnMenu class]] &&
          ((OwnMenu *)entry.submenu).marker == 34);
    CHECK(entry.submenu.supermenu == copy && child.supermenu == root);
    CHECK(copy.appearance == dark && entry.submenu.appearance == light);
    root.appearance = light;
    CHECK(root.effectiveAppearance == light && copy.effectiveAppearance == dark);
    entry.submenu.appearance = nil;
    CHECK(!entry.submenu.appearance && [entry.submenu.effectiveAppearance.name isEqual:drawing.name] && child.appearance == light);
    copy.appearance = nil;
    CHECK(!copy.appearance && [copy.effectiveAppearance.name isEqual:drawing.name] && root.appearance == light);
    CHECK(NSApp.appearance == app && [NSAppearance.currentDrawingAppearance.name isEqual:drawing.name]);
    entry.title = @"Changed";
    CHECK([entry.title isEqual:@"Changed"] && [item.title isEqual:@"Entry"]);
    CHECK(copy.numberOfItems == 1 && entry.submenu.numberOfItems == 1);
    child.title = @"Disabled";
    CHECK(![root copy]);
    child.title = @"Child";
    item.title = @"Disabled";
    CHECK(![root copy]);
}

static void checkFontContext(void) {
    uint32_t pixels[3][48 * 40] = {0}, blank[48 * 40] = {0};
    CGContextRef ctx[3];
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGAffineTransform matrix = CGAffineTransformMakeScale(1.25, .875);
    for (int i = 0; i < 3; i++) {
        ctx[i] = CGBitmapContextCreate(pixels[i], 48, 40, 8, 48 * 4, rgb, kCGImageAlphaPremultipliedLast);
        CGContextSetTextMatrix(ctx[i], matrix);
        CGContextSetGrayFillColor(ctx[i], 0, 1);
    }
    NSFont *font = [NSFont systemFontOfSize:23.5];
    CTFontRef text = (__bridge CTFontRef)font;
    CGFontRef face = CTFontCopyGraphicsFont(text, NULL);
    UniChar letter = 'W';
    CGGlyph glyph = 0;
    CGPoint at = {4, 8};
    CHECK(face && CTFontGetGlyphsForCharacters(text, &letter, &glyph, 1));
    CGContextSetFont(ctx[0], face);
    CGContextSetFontSize(ctx[0], font.pointSize);
    CGContextShowGlyphsAtPositions(ctx[0], &glyph, &at, 1);
    CHECK(memcmp(pixels[0], blank, sizeof blank) != 0);

    NSGraphicsContext *before = NSGraphicsContext.currentContext;
    @autoreleasepool {
        NSGraphicsContext *target = [NSGraphicsContext graphicsContextWithCGContext:ctx[1] flipped:NO];
        NSGraphicsContext *current = [NSGraphicsContext graphicsContextWithCGContext:ctx[2] flipped:NO];
        NSGraphicsContext.currentContext = current;
        [font setInContext:target];
        CHECK(NSGraphicsContext.currentContext == current && CGAffineTransformEqualToTransform(CGContextGetTextMatrix(ctx[1]), matrix));
        CGContextShowGlyphsAtPositions(ctx[1], &glyph, &at, 1);
        CHECK(!memcmp(pixels[1], pixels[0], sizeof blank));
        CGContextShowGlyphsAtPositions(ctx[2], &glyph, &at, 1);
        CHECK(!memcmp(pixels[2], blank, sizeof blank) && CGAffineTransformEqualToTransform(CGContextGetTextMatrix(ctx[2]), matrix));
        [font set];
        CHECK(NSGraphicsContext.currentContext == current && CGAffineTransformEqualToTransform(CGContextGetTextMatrix(ctx[2]), matrix));
        CHECK(current.CGContext == ctx[2] && target.CGContext == ctx[1]);
        CGContextShowGlyphsAtPositions(ctx[2], &glyph, &at, 1);
        CHECK(!memcmp(pixels[2], pixels[0], sizeof blank));
        NSGraphicsContext.currentContext = before;
    }
    CGFontRelease(face);
    CGColorSpaceRelease(rgb);
    for (int i = 0; i < 3; i++) CGContextRelease(ctx[i]);
}

static void checkMenuSize(void) {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Menu"];
    CHECK(NSEqualSizes(menu.size, NSZeroSize));
    NSMenuItem *first = [menu addItemWithTitle:@"One" action:NULL keyEquivalent:@""];
    NSSize row = menu.size;
    CHECK(row.width == 148 && row.height == 38);
    first.enabled = NO;
    CHECK(NSEqualSizes(row, menu.size));
    [menu addItem:[NSMenuItem separatorItem]];
    NSMenuItem *last = [menu addItemWithTitle:@"A much longer title for the last menu entry" action:NULL keyEquivalent:@""];
    NSSize all = menu.size;
    CHECK(all.width > row.width && all.height == row.height + 9 + 28);
    last.hidden = YES;
    CHECK(menu.size.width == row.width && menu.size.height == row.height + 9);
    menu.minimumWidth = all.width + 10;
    CHECK(menu.size.width == all.width + 10);
    [menu removeAllItems];
    CHECK(menu.size.height == 0 && menu.size.width == all.width + 10);
    NSMenuItem *dash = [menu addItemWithTitle:@"-" action:NULL keyEquivalent:@""];
    dash.enabled = YES;
    CHECK(menu.size.height == 19);
    dash.enabled = NO;
    CHECK(menu.size.height == row.height);
}

static void checkMainWindow(void) {
    NSWindow *a = testWindow([NSWindow class], 100), *b = testWindow([OwnWindow class], 300);
    [b orderFront:nil]; [a makeKeyAndOrderFront:nil];
    CHECK(NSApp.keyWindow == a && NSApp.mainWindow == a && a.mainWindow);
    [NSApp _setMainWindow:b];
    CHECK(NSApp.mainWindow == b && b.mainWindow && !a.mainWindow && NSApp.keyWindow == a);
    [NSApp _setMainWindow:b];
    CHECK(NSApp.mainWindow == b && b.mainWindow && !a.mainWindow && a.keyWindow && !b.keyWindow);
    [NSApp hide:nil];
    CHECK(!NSApp.keyWindow && !NSApp.mainWindow);
    [NSApp unhide:nil];
    CHECK(NSApp.keyWindow == a && NSApp.mainWindow == b);
    NSWindow *c = testWindow([OwnWindow class], 500);
    b.canHide = c.canHide = NO;
    [c orderFront:nil];
    [NSApp hide:nil];
    CHECK(NSApp.keyWindow == c && NSApp.mainWindow == b);
    [NSApp unhide:nil];
    CHECK(NSApp.keyWindow == a && NSApp.mainWindow == b);
    [c close];
    b.canHide = YES;
    [NSApp _setMainWindow:nil];
    CHECK(!NSApp.mainWindow && NSApp.keyWindow == a);
    [NSApp _setMainWindow:nil];
    CHECK(!NSApp.mainWindow && !a.mainWindow && !b.mainWindow && NSApp.keyWindow == a);
    [b makeMainWindow];
    CHECK(NSApp.mainWindow == b && b.mainWindow && NSApp.keyWindow == a);
    [b orderOut:nil];
    CHECK(NSApp.mainWindow != b && !b.mainWindow && NSApp.keyWindow == a);
    [b orderFront:nil]; [NSApp _setMainWindow:b];
    CHECK(NSApp.mainWindow == b && b.mainWindow && NSApp.keyWindow == a);
    [b close];
    CHECK(NSApp.mainWindow != b && !b.mainWindow && NSApp.keyWindow == a);
    [a close];
}

static void checkColorPanel(void) {
    NSColorPanel *panel = NSColorPanel.sharedColorPanel;
    NSView *content = panel.contentView, *palette = nil;
    NSSize size = content.frame.size;
    NSView *well = nil;
    for (NSView *v in content.subviews) {
        if ([v isKindOfClass:NSControl.class]) well = v;
        else if (v.frame.size.width >= 288 && v.frame.size.height >= 144) palette = v;
    }
    CHECK(well && palette && NSContainsRect(content.bounds, palette.frame));
    NSColor *original = panel.color;
    CellTarget *target = [CellTarget new];
    [panel setTarget:target]; [panel setAction:@selector(hit:)];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    __block int notices = 0;
    id token = [center addObserverForName:NSColorPanelColorDidChangeNotification object:panel queue:nil
                              usingBlock:^(NSNotification *note) { notices++; }];
    for (int i = 0; i < 2; i++) {
        if (i) {
            // Qt wraps the native content in a larger view, leaving space for its buttons.
            [panel setContentSize:NSMakeSize(size.width + 80, size.height + 100)];
            panel.contentView = [[NSView alloc] initWithFrame:content.bounds];
            content.frame = NSMakeRect(32, 60, size.width, size.height - 40);
            [panel.contentView addSubview:content];
        }
        panel.color = NSColor.blueColor;
        CHECK(notices == i && target->hits == i);
        NSPoint point = [palette convertPoint:NSMakePoint(12, 12) toView:nil];
        CHECK(well && NSContainsRect(content.bounds, well.frame) && palette && NSContainsRect(content.bounds, palette.frame) && [panel.contentView hitTest:point] == palette);
        if (palette) for (int up = 0; up < 2; up++)
            [panel sendEvent:[NSEvent mouseEventWithType:up ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDown
                location:point modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1]];
        NSColor *rgb = [panel.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        CHECK(rgb.redComponent > .9 && rgb.greenComponent < .1 && rgb.blueComponent < .1);
        CHECK(notices == i + 1 && target->hits == i + 1);
    }
    [center removeObserver:token];
    [panel setAction:NULL]; [panel setTarget:nil];
    panel.color = original;
    panel.contentView = content;
    [panel setContentSize:size];
}

static void checkHiding(void) {
    [NSApplication sharedApplication];
    NSWindow *normal = testWindow([NSWindow class], 100), *fixed = testWindow([OwnWindow class], 300), *unseen = testWindow([NSWindow class], 500);
    CHECK(normal.canHide && fixed.canHide);
    normal.hidesOnDeactivate = YES;
    normal.canHide = NO;
    CHECK(!normal.canHide && normal.hidesOnDeactivate && fixed.canHide && !fixed.hidesOnDeactivate);
    normal.canHide = YES;
    fixed.canHide = NO;
    CHECK(normal.canHide && normal.hidesOnDeactivate && !fixed.canHide && !fixed.hidesOnDeactivate);
    fixed.canHide = YES;
    CHECK(fixed.canHide && !fixed.hidesOnDeactivate);
    fixed.canHide = NO;
    normal.hidesOnDeactivate = NO;
    [fixed orderFront:nil]; [normal makeKeyAndOrderFront:nil];
    CHECK(normal.visible && fixed.visible && !unseen.visible);
    [NSApp hide:nil];
    CHECK(NSApp.hidden && !normal.visible && fixed.visible && !unseen.visible);
    [normal makeKeyWindow];
    CHECK(NSApp.keyWindow == fixed);
    [normal orderFront:nil];
    CHECK(!normal.visible && NSApp.keyWindow == fixed);
    [NSApp hide:nil];
    CHECK(!normal.visible && fixed.visible && !unseen.visible);
    [NSApp unhide:nil];
    CHECK(!NSApp.hidden && NSApp.keyWindow == normal);
    CHECK(normal.visible && fixed.visible && !unseen.visible);
    [NSApp unhide:nil];
    CHECK(normal.visible && fixed.visible && !unseen.visible);
    [NSApp hide:nil];
    CHECK(!normal.visible && fixed.visible && !unseen.visible);
    fixed.canHide = YES;
    [fixed orderFront:nil];
    CHECK(!fixed.visible && !fixed.keyWindow && NSApp.hidden);
    fixed.canHide = NO;
    [fixed makeKeyAndOrderFront:nil];
    CHECK(fixed.visible && fixed.keyWindow && !normal.visible);
    [normal orderOut:nil];
    [NSApp unhide:nil];
    CHECK(!normal.visible && fixed.visible && !unseen.visible);
    [normal close]; [fixed close]; [unseen close];
}

// Exercise the extra autorelease used by older non-ARC clients.
extern void *legacyAutorelease(void *) __asm__("_objc_autorelease");
static void systemFonts(void) {
    __weak NSFont *ordinary;
    __weak NSFont *emphasized;
    __weak NSFont *temporary;
    CGFloat size = [NSFont systemFontSize];
    @autoreleasepool {
        ordinary = [NSFont systemFontOfSize:0];
        emphasized = [NSFont boldSystemFontOfSize:size];
        temporary = [NSFont boldSystemFontOfSize:size + 1];
        CHECK(ordinary && emphasized && temporary && ordinary != emphasized);
        CHECK(ordinary.pointSize == size && emphasized.pointSize == size && temporary.pointSize == size + 1);
        CHECK([NSFont systemFontOfSize:size weight:NSFontWeightBold] == emphasized);
    }
    CHECK(!temporary && ordinary && emphasized);
    for (int i = 0; i < 3; i++) @autoreleasepool {
        legacyAutorelease((__bridge void *)[NSFont boldSystemFontOfSize:size]);
    }
    CHECK(ordinary == [NSFont systemFontOfSize:size] && emphasized == [NSFont boldSystemFontOfSize:0]);
    CHECK(emphasized.fontName.length && emphasized.pointSize == size && emphasized.classForKeyedArchiver == [NSFont class]);
    CTFontRef f = CTFontCreateUIFontForLanguage(kCTFontUIFontEmphasizedSystem, 0, NULL);
    CHECK((__bridge NSFont *)f == emphasized);
    if (f) CFRelease(f);
    CHECK(emphasized == [NSFont boldSystemFontOfSize:size]);
}

int main(void) {
    @autoreleasepool {
        systemFonts();
        WebView *legacy = [[WebView alloc] initWithFrame:NSZeroRect];
        WebView *other = [[WebView alloc] initWithFrame:NSZeroRect];
        CHECK(!legacy.frameLoadDelegate && ![NSView instancesRespondToSelector:@selector(setFrameLoadDelegate:)]);
        @autoreleasepool {
            NSObject *first = [NSObject new], *second = [NSObject new];
            [legacy setValue:first forKey:@"frameLoadDelegate"];
            CHECK(legacy.frameLoadDelegate == first && !other.frameLoadDelegate);
            legacy.frameLoadDelegate = second;
            CHECK([legacy valueForKey:@"frameLoadDelegate"] == second);
            [legacy setValue:nil forKey:@"frameLoadDelegate"];
            CHECK(!legacy.frameLoadDelegate);
            legacy.frameLoadDelegate = first;
            CHECK(legacy.frameLoadDelegate == first);
        }
        CHECK(!legacy.frameLoadDelegate);
        // TextMate registers a scheme while it starts, and waits for an answer to each load.
        [WebView registerURLSchemeAsLocal:@"help"];
        Listener *heard = [Listener new]; legacy.frameLoadDelegate = heard;
        [[legacy mainFrame] loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"https://example.org/old"]]];
        CHECK(!heard->started && [[legacy mainFrameURL] isEqual:@"https://example.org/old"]);
        for (int i = 0; i < 100 && !heard->failed; i++) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.02]];
        CHECK(heard->started == 1 && heard->failed == 1 && heard->frame == [legacy mainFrame] && heard->error.localizedDescription.length);
        [legacy close]; CHECK(!legacy.frameLoadDelegate);
        WKWebViewConfiguration *set = [[WKWebViewConfiguration alloc] init]; [[set userContentController] addUserScript:[[WKUserScript alloc] initWithSource:@"1" injectionTime:0 forMainFrameOnly:YES]];
        WKWebView *web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 100, 80) configuration:set]; Watcher *w = [[Watcher alloc] init]; [web setNavigationDelegate:w];
        CHECK([[[[[web configuration] userContentController] userScripts] firstObject] isKindOfClass:[WKUserScript class]]);
        id n = [web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"https://example.org/"]]]; __block int answered = 0; __block __unsafe_unretained NSString *why = nil; [web evaluateJavaScript:@"1" completionHandler:^(id r, NSError *e) { answered = !r && e; why = e.localizedDescription; }];
        CHECK(n && !w->started && [[[web URL] host] isEqual:@"example.org"]);
        for (int i = 0; i < 100 && !(w->error && answered); i++) [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:.02]];
        CHECK(w->started == 1 && w->same); CHECK([[w->error domain] isEqual:NSURLErrorDomain] && [[w->error localizedDescription] length]); CHECK(answered == 1);
        @autoreleasepool { for (int i = 0; i < 200; i++) (void)[NSString stringWithFormat:@"something else in the same memory %d", i]; } CHECK([why isEqual:@"A JavaScript exception occurred"]); // PrusaSlicer keeps it without a claim

        NSImage *picture = [[NSImage alloc] initWithSize:NSMakeSize(12, 7)]; NSTextAttachment *a = [[NSTextAttachment alloc] init]; [a setImage:picture];
        NSAttributedString *t = [NSAttributedString attributedStringWithAttachment:a]; CHECK([t length] == 1 && [[t string] characterAtIndex:0] == 0xfffc && [t attribute:@"NSAttachment" atIndex:0 effectiveRange:NULL] == a); CHECK([[a attachmentCell] cellSize].width == 12);
        NSURLCredential *c = [NSURLCredential credentialWithUser:@"u" password:@"p" persistence:1]; CHECK([[c user] isEqual:@"u"] && [c hasPassword] && [[c password] isEqual:@"p"]);

        uint32_t pixels[100 * 4] = {0}; CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB(); CGContextRef g = CGBitmapContextCreate(pixels, 100, 4, 8, 400, rgb, kCGImageAlphaPremultipliedLast);
        Track bar = {.bounds = {{0, 0}, {100, 4}}, .most = 200, .value = 50, .attributes = 1, .enabled = 1}; CHECK(!HIThemeDrawTrack(&bar, NULL, g, 0)); CHECK(pixels[5] == pixels[20] && pixels[30] == pixels[95] && pixels[20] != pixels[30]); bar.value = 999; HIThemeDrawTrack(&bar, NULL, g, 0); CHECK(pixels[95] == pixels[5]);
        CGColorRef k = NULL; CHECK(!HIThemeBrushCreateCGColor(1, &k) && k); CGColorRelease(k); CHECK(!strcmp(GetMacOSStatusErrorString(-43), "fnfErr") && !*GetMacOSStatusErrorString(-99999));
        SInt16 extraH = -1, extraW = -1;
        CHECK(!GetThemeMenuItemExtra(0, &extraH, &extraW) && extraH == 0 && extraW == 8);
        CHECK(!GetThemeMenuItemExtra(1, &extraH, &extraW) && extraW == 24);
        CHECK(!GetThemeMenuItemExtra(0x8000, &extraH, &extraW) && extraW == 32);
        CHECK(!GetThemeMenuItemExtra(0x8101, &extraH, &extraW) && extraH == 0 && extraW == 48);
        CHECK(!GetThemeMenuItemExtra(0x8002, &extraH, &extraW) && extraW == 8);
        CHECK(GetThemeMenuItemExtra(4, &extraH, &extraW) == -50 && GetThemeMenuItemExtra(0, NULL, &extraW) == -50);
        CHECK(!GetThemeMenuSeparatorHeight(&extraH) && extraH == 9 && GetThemeMenuSeparatorHeight(NULL) == -50);
        CHECK(HIThemeGetUIFontType(0) == kCTFontUIFontSystem && HIThemeGetUIFontType(5) == kCTFontUIFontApplication);
        CHECK(HIThemeGetUIFontType(8) == kCTFontUIFontEmphasizedSystemDetail && HIThemeGetUIFontType(9) == kCTFontUIFontNone);
        CHECK(HIThemeGetUIFontType(99) == kCTFontUIFontNone && HIThemeGetUIFontType(100) == kCTFontUIFontMenuTitle);
        CHECK(HIThemeGetUIFontType(108) == kCTFontUIFontToolbar && HIThemeGetUIFontType(109) == kCTFontUIFontMiniSystem);
        CHECK(HIThemeGetUIFontType(110) == kCTFontUIFontNone && HIThemeGetUIFontType(65535) == kCTFontUIFontNone);
        CTFontRef uiFont = CTFontCreateUIFontForLanguage(HIThemeGetUIFontType(1), 0, NULL);
        CHECK(uiFont && CTFontGetSize(uiFont) > 0);
        if (uiFont) CFRelease(uiFont);
        NSFont *baseFont = [NSFont systemFontOfSize:13.5];
        for (NSUInteger mode = 0; mode <= NSFontAntialiasedIntegerAdvancementsRenderingMode; ++mode) {
            NSFont *face = [baseFont screenFontWithRenderingMode:mode];
            CHECK(face && [face.familyName isEqual:baseFont.familyName] && face.pointSize == baseFont.pointSize);
            CHECK(face.ascender > 0 && face.descender <= 0 && face.maximumAdvancement.width > 0);
        }
        CHECK([baseFont screenFontWithRenderingMode:NSFontAntialiasedRenderingMode] == baseFont.printerFont);
        UniChar chars[] = {'W', ' '};
        CGGlyph glyphs[2] = {0};
        CTFontRef textFont = (__bridge CTFontRef)baseFont;
        CHECK(CTFontGetGlyphsForCharacters(textFont, chars, glyphs, 2));
        for (int i = 0; i < 2; ++i) {
            CGSize expected = CGSizeZero;
            CTFontGetAdvancesForGlyphs(textFont, kCTFontOrientationHorizontal, glyphs + i, &expected, 1);
            CHECK(expected.width > 0 && NSEqualSizes([baseFont advancementForGlyph:glyphs[i]], expected));
            CHECK(NSEqualSizes([baseFont advancementForCGGlyph:glyphs[i]], expected));
        }
        CGGlyph missingGlyph = 0;
        CGSize missingAdvance = CGSizeZero;
        CTFontGetAdvancesForGlyphs(textFont, kCTFontOrientationHorizontal, &missingGlyph, &missingAdvance, 1);
        CHECK(NSEqualSizes([baseFont advancementForCGGlyph:0], missingAdvance));
        CHECK(baseFont.renderingMode == NSFontAntialiasedRenderingMode);
        CHECK(NSEqualSizes([baseFont advancementForGlyph:NSNullGlyph], NSZeroSize));
        CHECK(NSEqualSizes([baseFont advancementForGlyph:NSControlGlyph], NSZeroSize));
        CHECK(NSEqualSizes([baseFont advancementForGlyph:0x10000u + glyphs[0]], NSZeroSize));
        CHECK(NSEqualSizes([baseFont advancementForGlyph:(NSGlyph)CTFontGetGlyphCount(textFont)], NSZeroSize));
        CHECK(![baseFont screenFontWithRenderingMode:(NSFontRenderingMode)99]);

        char s[64]; CHECK(sprintf_l(s, (locale_t)&_c_locale, "%.1f", 2.5) == 3 && !strcmp(s, "2.5")); CHECK(sprintf_l(s, NULL, "%d %.2f %s", 7, 1.5, "x") == 8 && !strcmp(s, "7 1.50 x") && listed(s, "%s-%lld", "a", 1ll << 40) == 15 && !strcmp(s, "a-1099511627776"));
        Statistics m = {0}; malloc_zone_statistics(NULL, &m); CHECK(m.in_use > 100000 && m.most >= m.in_use);
        // What wxWidgets asks of cells, views and tables.
        NSButtonCell *lone = [[NSButtonCell alloc] init]; [lone setButtonType:NSButtonTypeSwitch]; [lone setImagePosition:NSImageOnly]; CHECK([lone imagePosition] == NSImageOnly);
        NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 80, 20)]; [field setFormatter:[[NSNumberFormatter alloc] init]]; [field setObjectValue:@12]; CHECK([[field stringValue] isEqual:@"12"]); [field setStringValue:@"34"]; CHECK([[field objectValue] isEqual:@34]);
        NSBox *box = [[NSBox alloc] initWithFrame:NSMakeRect(0, 0, 300, 300)]; [[box contentView] addSubview:field]; [box sizeToFit]; CHECK([box frame].size.width < 200 && [box frame].size.width >= 80);
        NSTableView *grid = [[NSTableView alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)]; for (NSString *n in @[@"a", @"b"]) { NSTableColumn *c = [[NSTableColumn alloc] initWithIdentifier:n]; [c setWidth:50]; [grid addTableColumn:c]; } CHECK([grid rectOfColumn:1].origin.x == 50 && [grid rectOfColumn:1].size.width == 50 && NSIsEmptyRect([grid rectOfColumn:2]));
        // A type of the clipboard that nobody declared still gets a name, and the name leads back to it.
        extern CFStringRef UTTypeCreatePreferredIdentifierForTag(CFStringRef, CFStringRef, CFStringRef), UTTypeCopyPreferredTagWithClass(CFStringRef, CFStringRef);
        const CFStringRef board = CFSTR("com.apple.nspboard-type"); CFStringRef own = UTTypeCreatePreferredIdentifierForTag(board, CFSTR("MozillaTestType"), NULL), back = own ? UTTypeCopyPreferredTagWithClass(own, board) : NULL;
        CHECK(own && CFStringHasPrefix(own, CFSTR("dyn."))); CHECK(back && CFEqual(back, CFSTR("MozillaTestType")));
        CFStringRef plain = UTTypeCreatePreferredIdentifierForTag(board, CFSTR("NSStringPboardType"), NULL); CHECK(plain && CFEqual(plain, CFSTR("public.utf8-plain-text")));
        // The rights in the own signature can be read. The program does not count as signed for that.
        extern int SecCodeCopySelf(unsigned, CFTypeRef *), SecCodeCopySigningInformation(CFTypeRef, unsigned, CFDictionaryRef *), SecCodeCheckValidity(CFTypeRef, unsigned, CFTypeRef); extern const CFStringRef kSecCodeInfoEntitlementsDict;
        CFTypeRef code = NULL; CFDictionaryRef says = NULL; CHECK(!SecCodeCopySelf(0, &code) && !SecCodeCopySigningInformation(code, 4, &says)); CHECK(says && CFDictionaryGetValue(says, kSecCodeInfoEntitlementsDict)); CHECK(SecCodeCheckValidity(code, 0, NULL) != 0);
        CHECK(index("a-b", '-') && !index("ab", '-')); CHECK(![NSURL URLByResolvingAliasFileAtURL:[NSURL fileURLWithPath:@"/not/there"] options:0 error:NULL]);
        // A method keeps its function if it is given none.
        Method describe = class_getInstanceMethod([NSURL class], @selector(path)); CHECK(!method_setImplementation(describe, NULL) && [[[NSURL fileURLWithPath:@"/a"] path] isEqual:@"/a"]);
        // SWT, the interface of Eclipse and DBeaver, asks the screen for its resolution under this name.
        extern NSString *const NSDeviceResolution; CHECK([[[[NSScreen mainScreen] deviceDescription] objectForKey:NSDeviceResolution] sizeValue].width >= 72);
        [box setTitle:@"Colours"]; CHECK([[[box titleCell] stringValue] isEqual:@"Colours"]); [[box titleCell] setFont:[NSFont systemFontOfSize:20]]; CHECK([[box titleFont] pointSize] == 20);
        // Java asks whether there is a desktop.
        extern int SessionGetInfo(unsigned, unsigned *, unsigned *); unsigned session = 0, what = 0; CHECK(!SessionGetInfo(~0u, &session, &what) && session && what & 0x10);
        CHECK([@"Mac OS X" isCaseInsensitiveLike:@"mac*"] && ![@"Mac OS X" isLike:@"mac*"] && [@"Mac" isLike:@"M?c"]);
        // Toolkits put cells of their own into the controls.
        CHECK([OwnSearch cellClass] != [OwnCell class]); [OwnSearch setCellClass:[OwnCell class]]; CHECK([OwnSearch cellClass] == [OwnCell class] && [NSSearchField cellClass] != [OwnCell class] && [[[[OwnSearch alloc] initWithFrame:NSMakeRect(0, 0, 90, 20)] cell] isKindOfClass:[OwnCell class]]);
        {
            NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 300, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES]; NSView *c = w.contentView, *f = c.superview, *in = [[NSView alloc] initWithFrame:NSMakeRect(10, 20, 30, 40)]; [c addSubview:in];
            CHECK(f && f == c.superview && !f.superview && f.window == w && f.subviews.count == 1 && f.subviews[0] == c && f.frame.size.height == w.frame.size.height);
            CHECK(NSEqualRects([in convertRect:in.bounds toView:f], NSMakeRect(10, 20, 30, 40)) && in.superview == c && ![[NSView alloc] init].superview);
        }
        {
            // Chromium asks after every word that is typed, and wants the answer later.
            NSSpellChecker *spelling = [NSSpellChecker sharedSpellChecker]; dispatch_semaphore_t answered = dispatch_semaphore_create(0);
            __block NSInteger first = 0, second = 0; __block NSUInteger found = 9, words = 9; NSRange all = NSMakeRange(0, 9);
            NSInteger a = [spelling requestCheckingOfString:@"two words" range:all types:2 options:nil inSpellDocumentWithTag:1 completionHandler:^(NSInteger n, NSArray *r, id w, NSInteger c) { first = n; found = r ? r.count : 9; dispatch_semaphore_signal(answered); }];
            NSInteger b = [spelling requestCandidatesForSelectedRange:all inString:@"two words" types:2 options:nil inSpellDocumentWithTag:1 completionHandler:^(NSInteger n, NSArray *r) { second = n; words = r ? r.count : 9; dispatch_semaphore_signal(answered); }];
            for (int i = 0; i < 2; i++) CHECK(!dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)));
            CHECK(a && b && a != b && first == a && second == b && !found && !words);
            CHECK([spelling requestCheckingOfString:@"" range:NSMakeRange(0, 0) types:0 options:nil inSpellDocumentWithTag:1 completionHandler:nil] > b);
            NSInteger count = 0; id kind = @""; NSArray *none = [spelling checkString:@"two words" range:all types:2 options:nil inSpellDocumentWithTag:1 orthography:&kind wordCount:&count];
            CHECK(none && !none.count && !kind && count == -1 && !spelling.spellingPanel);
        }
        {
            // Captions of films: a colour that belongs to the caller, and the film may choose its own.
            MACaptionAppearanceBehavior b = -1; CGColorRef c = MACaptionAppearanceCopyForegroundColor(kMACaptionAppearanceDomainUser, &b), back = MACaptionAppearanceCopyBackgroundColor(kMACaptionAppearanceDomainUser, NULL);
            CHECK(c && back && CGColorGetNumberOfComponents(c) == 4 && CGColorGetComponents(c)[0] == 1 && CGColorGetComponents(back)[0] == 0 && b == kMACaptionAppearanceBehaviorUseContentIfAvailable); CGColorRelease(c); CGColorRelease(back);
            CTFontDescriptorRef d = MACaptionAppearanceCopyFontDescriptorForStyle(kMACaptionAppearanceDomainUser, &b, kMACaptionAppearanceFontStyleMonospacedWithSerif); CFTypeRef name = d ? CTFontDescriptorCopyAttribute(d, kCTFontNameAttribute) : NULL;
            CHECK(name && MACaptionAppearanceGetForegroundOpacity(kMACaptionAppearanceDomainUser, NULL) == 1 && MACaptionAppearanceGetRelativeCharacterSize(kMACaptionAppearanceDomainUser, &b) == 1 && MACaptionAppearanceGetTextEdgeStyle(kMACaptionAppearanceDomainUser, &b) == kMACaptionAppearanceTextEdgeStyleNone);
            if (name) CFRelease(name); if (d) CFRelease(d);
        }
        {
            // Cells that follow the mouse themselves, as in buttons of ONLYOFFICE.
            CellTarget *t = [CellTarget new]; NSButton *k = [NSButton buttonWithTitle:@"Go" target:t action:@selector(hit:)]; k.frame = NSMakeRect(0, 0, 80, 30);
            for (int out = 0; out < 2; out++) {
                NSEvent *e[2]; for (int i = 0; i < 2; i++) e[i] = [NSEvent mouseEventWithType:i ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDown location:NSMakePoint(i && out ? 200 : 10, 10) modifierFlags:0 timestamp:1 windowNumber:0 context:nil eventNumber:0 clickCount:1 pressure:1];
                [NSApp postEvent:e[1] atStart:NO]; CHECK([(id<Follows>)k.cell trackMouse:e[0] inRect:k.bounds ofView:k untilMouseUp:YES] == !out && t->hits == 1);
            }
            NSBezierPath *p = [NSBezierPath bezierPath]; [p moveToPoint:NSMakePoint(0, 0)]; [p appendBezierPathWithArcFromPoint:NSMakePoint(10, 0) toPoint:NSMakePoint(10, 10) radius:5]; CHECK(fabs(p.currentPoint.x - 10) < 1e-9 && fabs(p.currentPoint.y - 5) < 1e-9);
            NSFont *font = [NSFont systemFontOfSize:12]; CHECK([[font performSelector:NSSelectorFromString(@"printerFont")] pointSize] == 12 && [[font performSelector:NSSelectorFromString(@"coveredCharacterSet")] characterIsMember:'a'] && [k performSelector:NSSelectorFromString(@"selectedCell")] == k.cell);
            NSString *no = nil; CHECK(![NSFontManager.sharedFontManager availableMembersOfFontFamily:@"No such family"] && ![NSFontManager.sharedFontManager availableMembersOfFontFamily:no] && [NSFontManager.sharedFontManager availableMembersOfFontFamily:@"Inter"].count);
            NSColorList *system = [NSColorList colorListNamed:@"System"];
            CHECK(system && ![system isEditable] && [[system allKeys] containsObject:@"textColor"]);
            NSColor *ink = [system colorWithKey:@"textColor"];
            CHECK([ink isEqual:NSColor.textColor]);
            NSColorList *own = [[NSColorList alloc] initWithName:@"Private"];
            [own setColor:NSColor.redColor forKey:@"textColor"];
            CHECK([own isEditable] && [[own colorWithKey:@"textColor"] isEqual:NSColor.redColor]);
            // Keep the same colour while the program switches appearance.
            for (int i = 0; i < 2; i++) {
                [NSApp setAppearance:[NSAppearance appearanceNamed:i ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua]];
                CGFloat w = [[NSColor.windowBackgroundColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace] redComponent];
                CHECK([NSApp.effectiveAppearance.name isEqual:i ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua] && (i ? w < .3 : w > .7));
                NSColor *resolved = [ink colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                CHECK([resolved isEqual:[NSColor.textColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace]] && (i ? resolved.redComponent > .7 : resolved.redComponent < .3));
            }
            NSApp.appearance = nil; CHECK(!NSApp.appearance && NSApp.effectiveAppearance);
            CHECK(![NSColor performSelector:NSSelectorFromString(@"colorNamed:") withObject:@"nothing"]); [k performSelector:NSSelectorFromString(@"invalidateRestorableState")];
        }
        checkHiding();
        checkFullScreenSizes();
        checkDrawingFocus(g);
        checkKeyWindow();
        checkMainWindow();
        checkMenuCopy();
        checkMenuSize();
        checkFontContext();
        checkColorPanel();
        printf("pieces: %d checks, %d failures\n", checks, failures);
    }
    return failures != 0;
}
